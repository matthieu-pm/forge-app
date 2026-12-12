#!/usr/bin/env python3
"""Run the Neon-guarded PostgreSQL suites against a disposable local cluster.

These suites normally run only against the Neon staging branch. This runner
starts a throwaway loopback cluster it owns, creates one fresh database per
suite for this run, and opts into the guards' "disposable-local" target with a
run ID. It never reuses an existing listener, loads dotenv files, inherits
external test credentials or connects anywhere but its own cluster.

Usage: python3 scripts/test-neon-guarded-postgres.py [file suffix ...]
"""

from contextlib import ExitStack, contextmanager
import fcntl
import json
import os
from pathlib import Path
import secrets
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent

# Each runs alone against its own fresh database, so no two suites share state.
# (file, database suffix, {variable: "url" | "file"}, migrated, extra env)
NEON_GUARDED_SUITES = (
    ("src/application/billing/member-capacity.postgres.test.ts", "member_capacity",
     {"FORGE_TEST_DATABASE_URL": "url"}, True,
     # Its documented mode for a database whose capacity triggers already exist.
     {"FORGE_TEST_REUSE_MEMBER_CAPACITY": "1"}),
    ("src/application/billing/subscription-reconciliation.postgres.test.ts", "billing",
     {"FORGE_BILLING_TEST_DATABASE_URL": "url"}, True, {}),
    ("src/application/billing/usage-ledger.postgres.test.ts", "usage",
     {"FORGE_USAGE_TEST_DATABASE_URL": "url"}, True, {}),
    ("src/application/billing/workspace-trial.postgres.test.ts", "trial",
     {"FORGE_TRIAL_TEST_DATABASE_URL": "url"}, True, {}),
    ("src/application/teams/team-capacity.postgres.test.ts", "team_capacity",
     {"FORGE_TEAM_CAPACITY_TEST_DATABASE_URL": "url"}, True, {}),
    ("src/application/teams/team-visibility.postgres.test.ts", "team_visibility",
     {"FORGE_TEST_DATABASE_URL": "url"}, True, {}),
    # Applies the complete history itself to an empty database.
    ("scripts/lib/serialized-migrations.postgres.test.ts", "migrations",
     {"FORGE_MIGRATION_TEST_DATABASE_URL": "url"}, False, {}),
    ("scripts/lib/integration-fixtures.postgres.test.ts", "fixtures",
     {"FORGE_FIXTURE_DATABASE_URL": "url"}, True, {}),
    ("src/application/operations/database-release-rehearsal.postgres.test.ts", "release_rehearsal",
     {"FORGE_FIXTURE_DATABASE_URL": "url"}, True, {}),
    ("src/application/commands/commands.postgres.test.ts", "commands",
     {"FORGE_COMMAND_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/documents/documents.postgres.test.ts", "documents",
     {"FORGE_DOCUMENT_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/imports/imports.postgres.test.ts", "imports",
     {"FORGE_ISSUE_HISTORY_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/issue-definitions/definitions.postgres.test.ts", "definitions",
     {"FORGE_DEFINITION_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/issues/issues.postgres.test.ts", "issues",
     {"FORGE_ISSUE_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/loops/loops.postgres.test.ts", "loops",
     {"FORGE_LOOP_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/operations/monitor.postgres.test.ts", "monitor",
     {"FORGE_OPERATIONS_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/planning/initiatives.postgres.test.ts", "initiatives",
     {"FORGE_ISSUE_HISTORY_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/planning/projects.postgres.test.ts", "projects",
     {"FORGE_ISSUE_HISTORY_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/preferences/preferences.postgres.test.ts", "preferences",
     {"FORGE_PREFERENCE_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/profiles/profiles.postgres.test.ts", "profiles",
     {"FORGE_PROFILE_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/resource-authorization.postgres.test.ts", "authorization",
     {"FORGE_AUTHZ_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/resources/team-resources.postgres.test.ts", "team_resources",
     {"FORGE_RESOURCE_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/templates/template-application.postgres.test.ts", "templates",
     {"FORGE_TEMPLATE_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/application/views/saved-views.postgres.test.ts", "saved_views",
     {"FORGE_SAVED_VIEWS_TEST_DATABASE_FILE": "file"}, True, {}),
    ("src/db/tenant-integrity.postgres.test.ts", "tenant_integrity",
     {"FORGE_TENANT_TEST_DATABASE_FILE": "file"}, True, {}),
)
# These also write to the staging private Blob store, a live provider, so they
# stay staging-only even though their database guard accepts local targets.
LIVE_PROVIDER_SUITES = (
    "src/adapters/files/uploads.postgres.test.ts",
    "src/adapters/files/file-delivery.postgres.test.ts",
)
# Shared with the Rust-rewrite reference runner, which takes the same lock.
POSTGRES_PORT = 56593
PROXY_PORT = 56594
OWNER = "forge_reference_test"
# The suites assert that ordinary application queries run as this non-owner
# role. It exists only inside the disposable loopback cluster; no guard trusts
# role names, and nothing here can reach the staging branch.
APPLICATION_ROLE = "forge_staging_web"


def run(command, environment, **kwargs):
    return subprocess.run(command, env=environment, check=True, **kwargs)


def hold_lock():
    """Queue behind any other run on this machine that uses the fixed ports.
    The kernel releases the lock when this process exits for any reason."""
    handle = (Path(tempfile.gettempdir()) / "forge-reference-postgres.lock").open("a+")
    try:
        fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        handle.seek(0)
        holder = handle.read().strip() or "unknown"
        print(f"Waiting for reference Postgres lock held by pid {holder}.", flush=True)
        fcntl.flock(handle, fcntl.LOCK_EX)
        print("Acquired reference Postgres lock.", flush=True)
    handle.seek(0)
    handle.truncate()
    handle.write(str(os.getpid()))
    handle.flush()
    return handle


def wait_for_free_ports():
    """A run without the lock can still hold the ports. Wait for it to leave;
    never connect to somebody else's listener."""
    announced = False
    while True:
        busy = []
        for port in (POSTGRES_PORT, PROXY_PORT):
            with socket.socket() as probe:
                try:
                    probe.bind(("127.0.0.1", port))
                except OSError:
                    busy.append(port)
        if not busy:
            return
        if not announced:
            print(f"Waiting for ports {busy} held by another run.", flush=True)
            announced = True
        time.sleep(5)


@contextmanager
def cluster(temporary, environment):
    """A fresh loopback cluster in this run's temporary directory."""
    data = temporary / "data"
    log = temporary / "postgres.log"
    with log.open("a") as output:
        run(["initdb", "-D", str(data), "-A", "trust", "-U", OWNER,
             "--no-locale", "--encoding=UTF8"], environment, stdout=output, stderr=output)
    try:
        run(["pg_ctl", "-D", str(data), "-l", str(log), "-o",
             f"-h 127.0.0.1 -p {POSTGRES_PORT} -k {shlex.quote(str(temporary))} -c shared_buffers=32MB",
             "-w", "start"], environment)
        yield f"postgresql://{OWNER}@127.0.0.1:{POSTGRES_PORT}"
    finally:
        # Only this run's unique data directory is ever stopped.
        if (data / "postmaster.pid").exists():
            run(["pg_ctl", "-D", str(data), "-m", "fast", "-w", "stop"], environment)


@contextmanager
def neon_local_proxy(temporary, environment):
    """Start the loopback Neon WebSocket proxy and wait until it answers."""
    log = (temporary / "neon-wsproxy.log").open("a")
    process = subprocess.Popen(
        [environment["FORGE_BUN"], str(ROOT / "scripts/neon-local-wsproxy.mjs"),
         str(PROXY_PORT), str(POSTGRES_PORT)],
        env=environment, stdout=log, stderr=log)
    try:
        for _ in range(100):
            if process.poll() is not None:
                raise RuntimeError(f"Neon WebSocket proxy exited with {process.returncode}")
            with socket.socket() as probe:
                if probe.connect_ex(("127.0.0.1", PROXY_PORT)) == 0:
                    break
            time.sleep(0.1)
        else:
            raise RuntimeError("Neon WebSocket proxy did not start")
        yield f"127.0.0.1:{PROXY_PORT}"
    finally:
        # Only the child this runner started is ever stopped.
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        log.close()


def run_suites(temporary, environment, selected):
    suites = [suite for suite in NEON_GUARDED_SUITES
              if not selected or any(suite[0].endswith(name) for name in selected)]
    if not suites:
        print("No Neon-guarded suite matches the selection.", file=sys.stderr)
        return 1
    run_id = secrets.token_hex(8)
    environment = dict(environment)
    environment["FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN"] = run_id
    prefix = f"forge_local_{run_id}_"
    shim = environment["FORGE_BUN"]

    results = []
    with ExitStack() as stack:
        server = stack.enter_context(cluster(temporary, environment))

        def admin(statement, database="postgres"):
            run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", f"{server}/{database}",
                 "-c", statement], environment, capture_output=True, text=True)

        admin(f"CREATE ROLE {APPLICATION_ROLE} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS")
        template = f"{prefix}template"
        admin(f'CREATE DATABASE "{template}"')
        run([shim, "apps/forge/scripts/migrate-disposable-local.ts", f"{server}/{template}"],
            environment, cwd=ROOT)
        grants = "\n".join([
            f"GRANT USAGE ON SCHEMA public TO {APPLICATION_ROLE};",
            f"GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO {APPLICATION_ROLE};",
            f"GRANT USAGE,SELECT ON ALL SEQUENCES IN SCHEMA public TO {APPLICATION_ROLE};",
            f"GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA public TO {APPLICATION_ROLE};",
            f"ALTER DEFAULT PRIVILEGES FOR ROLE {OWNER} IN SCHEMA public GRANT SELECT,INSERT,UPDATE,DELETE ON TABLES TO {APPLICATION_ROLE};",
            f"ALTER DEFAULT PRIVILEGES FOR ROLE {OWNER} IN SCHEMA public GRANT USAGE,SELECT ON SEQUENCES TO {APPLICATION_ROLE};",
            f"ALTER DEFAULT PRIVILEGES FOR ROLE {OWNER} IN SCHEMA public GRANT EXECUTE ON FUNCTIONS TO {APPLICATION_ROLE};",
        ])
        run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", f"{server}/{template}"],
            environment, input=grants, capture_output=True, text=True)
        environment["FORGE_DISPOSABLE_LOCAL_NEON_PROXY"] = stack.enter_context(
            neon_local_proxy(temporary, environment))
        for path, suffix, variables, migrated, extra in suites:
            database = f"{prefix}{suffix}"
            admin(f'CREATE DATABASE "{database}"' + (f' TEMPLATE "{template}"' if migrated else ""))
            # The guards check this marker before any fixture write.
            admin(f"COMMENT ON DATABASE \"{database}\" IS 'forge-disposable-local:{run_id}'")
            owner = f"{server}/{database}"
            application = owner.replace(OWNER, APPLICATION_ROLE, 1)
            suite_environment = {**environment, **extra}
            for variable, kind in variables.items():
                if kind == "url":
                    suite_environment[variable] = owner
                else:
                    credentials = temporary / f"{suffix}.json"
                    credentials.write_text(json.dumps(
                        {"connection": owner, "applicationConnection": application}))
                    suite_environment[variable] = str(credentials)
            print(f"\nRunning {path} against disposable local {database}.", flush=True)
            code = subprocess.run([shim, "x", "vitest", "run", path],
                                  cwd=ROOT / "apps/forge", env=suite_environment).returncode
            results.append((path, code))
    if not selected:
        for path in LIVE_PROVIDER_SUITES:
            print(f"Skipped (live staging Blob provider): {path}", flush=True)
    failed = [path for path, code in results if code]
    print(f"\nNeon-guarded suites on disposable local PostgreSQL: "
          f"{len(results) - len(failed)} of {len(results)} files passed.", flush=True)
    for path in failed:
        print(f"Failed: {path}", flush=True)
    return 1 if failed else 0


def main():
    selected = sys.argv[1:]
    for executable in ("initdb", "pg_ctl", "psql", "bun"):
        if not shutil.which(executable):
            print(f"Required local test tool is unavailable: {executable}", file=sys.stderr)
            return 1
    lock = hold_lock()  # noqa: F841 - held until the process exits
    wait_for_free_ports()
    real_bun = shutil.which("bun")
    # Never pick up a developer's staging credentials or other fixture opt-ins.
    environment = {key: value for key, value in os.environ.items()
                   if key in {"PATH", "HOME", "TMPDIR", "TMP", "TEMP", "LANG", "TZ", "CI"}
                   or key.startswith("LC_")}
    # Postgres refuses to start without a locale on macOS.
    environment.setdefault("LANG", "en_US.UTF-8")
    environment.setdefault("LC_ALL", "en_US.UTF-8")
    environment["VITEST_MAX_WORKERS"] = "2"
    with tempfile.TemporaryDirectory(prefix="forge-neon-guarded-pg-") as temporary_name:
        temporary = Path(temporary_name)
        binaries = temporary / "bin"
        binaries.mkdir()
        # Disable Bun's automatic dotenv loading, including in nested `bun` calls.
        shim = binaries / "bun"
        shim.write_text(f'#!/bin/sh\nexec {shlex.quote(real_bun)} --no-env-file "$@"\n')
        shim.chmod(0o700)
        environment["PATH"] = f'{binaries}{os.pathsep}{environment["PATH"]}'
        environment["FORGE_BUN"] = str(shim)
        return run_suites(temporary, environment, selected)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as error:
        print(f"Disposable local PostgreSQL setup failed: {error}", file=sys.stderr)
        if error.stderr:
            print(error.stderr, file=sys.stderr)
        sys.exit(1)
    except (RuntimeError, OSError) as error:
        print(f"Disposable local PostgreSQL setup failed: {error}", file=sys.stderr)
        sys.exit(1)
