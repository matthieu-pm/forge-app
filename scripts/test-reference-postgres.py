#!/usr/bin/env python3
"""Run all reference suites, including their explicitly local PostgreSQL cases.

Each fixed target belongs to a fresh cluster owned by this process. Never reuse
an existing listener, load dotenv files or inherit external test credentials.
The original test assertions and their target guards are unchanged.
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
FIXTURES = (
    ("FORGE_JOB_TEST_DATABASE_URL", 56464, "for64_jobs_test", "for64", True),
    ("FORGE_SLA_TEST_DATABASE_URL", 56525, "for125_sla_test", "forge_reference_test", True),
    # This suite applies the journal itself and records its own checkpoints.
    ("FORGE_PREF_IMPORT_TEST_DATABASE_URL", 55444, "for144_acceptance", "forge_reference_test", False),
    # These suites apply the ordered migration SQL themselves; FOR-69 also
    # rehearses its own migration inside a transaction before committing it.
    ("FORGE_OUTBOX_TEST_DATABASE_URL", 56433, "for33_outbox_test", "forge_reference_test", False),
    ("FORGE_INBOX_TEST_DATABASE_URL", 56565, "for65_inbox_test", "forge_reference_test", False),
    ("FORGE_RECURRING_TEST_DATABASE_URL", 56468, "for68_recurring_test", "forge_reference_test", False),
    ("FORGE_ROLLOVER_TEST_DATABASE_URL", 56469, "for69_cycles_test", "forge_reference_test", False),
)

# Suites whose guards accept the Neon staging branch or, since 5a, a
# disposable local database this runner creates per file for this run. Each
# runs alone against its own fresh database, so no two suites share state.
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
NEON_GUARDED_LIVE_PROVIDER_SUITES = (
    "src/adapters/files/uploads.postgres.test.ts",
    "src/adapters/files/file-delivery.postgres.test.ts",
)
NEON_GATE_VARIABLE = "FORGE_GATE_NEON_GUARDED"
NEON_LOCAL_POSTGRES_PORT = 56593
NEON_LOCAL_PROXY_PORT = 56594
NEON_LOCAL_OWNER = "forge_reference_test"
# The suites assert that ordinary application queries run as this non-owner
# role. It exists only inside the disposable loopback cluster; no guard trusts
# role names, and nothing here can reach the staging branch.
NEON_LOCAL_APPLICATION_ROLE = "forge_staging_web"


def run(command, environment, **kwargs):
    return subprocess.run(command, env=environment, check=True, **kwargs)


@contextmanager
def fixture(temporary, environment, port, name, user, migrate):
    directory = temporary / name
    directory.mkdir()
    data = directory / "data"
    log = directory / "postgres.log"
    # Refuse occupied targets before starting anything. A race also causes
    # pg_ctl to fail; we never fall back to connecting to somebody else's DB.
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", port))
    with log.open("a") as output:
        run(["initdb", "-D", str(data), "-A", "trust", "-U", user,
             "--no-locale", "--encoding=UTF8"], environment, stdout=output, stderr=output)
    connection = f"postgresql://{user}@127.0.0.1:{port}/{name}"
    try:
        run(["pg_ctl", "-D", str(data), "-l", str(log), "-o",
             f"-h 127.0.0.1 -p {port} -k {shlex.quote(str(temporary))} -c shared_buffers=32MB",
             "-w", "start"], environment)
        run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname",
             connection.rsplit("/", 1)[0] + "/postgres", "-c", f'CREATE DATABASE "{name}"'],
            environment, capture_output=True, text=True)
        if migrate:
            journal = json.loads((ROOT / "apps/forge/drizzle/meta/_journal.json").read_text())
            statements = []
            for entry in journal["entries"]:
                path = ROOT / "apps/forge/drizzle" / f'{entry["tag"]}.sql'
                statements.append("BEGIN;\n" + path.read_text() + "\nCOMMIT;\n")
            run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection],
                environment, input="\n".join(statements), capture_output=True, text=True)
            print(f"Applied all {len(statements)} reference migrations to {name}.", flush=True)
        yield connection
    finally:
        # Even a failed startup can leave our postmaster running. Only this
        # unique temporary data directory is ever stopped or removed.
        if (data / "postmaster.pid").exists():
            run(["pg_ctl", "-D", str(data), "-m", "fast", "-w", "stop"], environment)


def hold_reference_lock():
    """Queue behind any other run on this machine; the fixed ports and their
    guards in the reference suites stay unchanged. The kernel releases the
    lock when this process exits for any reason, including Ctrl-C."""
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
    """Runs from checkouts without the lock can still hold the fixed ports.
    Wait for them to leave; never connect to their listeners."""
    announced = False
    while True:
        busy = []
        ports = [port for _, port, *_ in FIXTURES] + [NEON_LOCAL_POSTGRES_PORT, NEON_LOCAL_PROXY_PORT]
        for port in ports:
            with socket.socket() as probe:
                try:
                    probe.bind(("127.0.0.1", port))
                except OSError:
                    busy.append(port)
        if not busy:
            return
        if not announced:
            print(f"Waiting for reference Postgres ports {busy} held by another run.", flush=True)
            announced = True
        time.sleep(5)


@contextmanager
def neon_local_proxy(temporary, environment):
    """Start the loopback Neon WebSocket proxy and wait until it answers."""
    log = (temporary / "neon-wsproxy.log").open("a")
    process = subprocess.Popen(
        [environment["FORGE_BUN"], str(ROOT / "scripts/neon-local-wsproxy.mjs"),
         str(NEON_LOCAL_PROXY_PORT), str(NEON_LOCAL_POSTGRES_PORT)],
        env=environment, stdout=log, stderr=log)
    try:
        for _ in range(100):
            if process.poll() is not None:
                raise RuntimeError(f"Neon WebSocket proxy exited with {process.returncode}")
            with socket.socket() as probe:
                if probe.connect_ex(("127.0.0.1", NEON_LOCAL_PROXY_PORT)) == 0:
                    break
            time.sleep(0.1)
        else:
            raise RuntimeError("Neon WebSocket proxy did not start")
        yield f"127.0.0.1:{NEON_LOCAL_PROXY_PORT}"
    finally:
        # Only the child this runner started is ever stopped.
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        log.close()


def run_neon_guarded_suites(temporary, environment, selected):
    """Run each Neon-guarded suite alone against its own fresh run-scoped database."""
    suites = [suite for suite in NEON_GUARDED_SUITES
              if not selected or any(suite[0].endswith(name) for name in selected)]
    if not suites:
        print("No Neon-guarded suite matches the selection.", file=sys.stderr)
        return 1
    run_id = secrets.token_hex(8)
    environment = dict(environment)
    environment["FORGE_DISPOSABLE_LOCAL_POSTGRES_RUN"] = run_id
    prefix = f"forge_local_{run_id}_"
    server = f"postgresql://{NEON_LOCAL_OWNER}@127.0.0.1:{NEON_LOCAL_POSTGRES_PORT}"
    shim = environment["FORGE_BUN"]

    def admin(statement):
        run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", f"{server}/postgres", "-c", statement],
            environment, capture_output=True, text=True)

    results = []
    with ExitStack() as stack:
        # The fixture's own database is only used for administration here.
        stack.enter_context(fixture(temporary, environment, NEON_LOCAL_POSTGRES_PORT,
                                    f"{prefix}admin", NEON_LOCAL_OWNER, False))
        admin(f"CREATE ROLE {NEON_LOCAL_APPLICATION_ROLE} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS")
        template = f"{prefix}template"
        admin(f'CREATE DATABASE "{template}"')
        run([shim, "apps/forge/scripts/migrate-disposable-local.ts", f"{server}/{template}"],
            environment, cwd=ROOT)
        grants = "\n".join([
            f"GRANT USAGE ON SCHEMA public TO {NEON_LOCAL_APPLICATION_ROLE};",
            f"GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO {NEON_LOCAL_APPLICATION_ROLE};",
            f"GRANT USAGE,SELECT ON ALL SEQUENCES IN SCHEMA public TO {NEON_LOCAL_APPLICATION_ROLE};",
            f"GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA public TO {NEON_LOCAL_APPLICATION_ROLE};",
            f"ALTER DEFAULT PRIVILEGES FOR ROLE {NEON_LOCAL_OWNER} IN SCHEMA public GRANT SELECT,INSERT,UPDATE,DELETE ON TABLES TO {NEON_LOCAL_APPLICATION_ROLE};",
            f"ALTER DEFAULT PRIVILEGES FOR ROLE {NEON_LOCAL_OWNER} IN SCHEMA public GRANT USAGE,SELECT ON SEQUENCES TO {NEON_LOCAL_APPLICATION_ROLE};",
            f"ALTER DEFAULT PRIVILEGES FOR ROLE {NEON_LOCAL_OWNER} IN SCHEMA public GRANT EXECUTE ON FUNCTIONS TO {NEON_LOCAL_APPLICATION_ROLE};",
        ])
        run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", f"{server}/{template}"],
            environment, input=grants, capture_output=True, text=True)
        environment["FORGE_DISPOSABLE_LOCAL_NEON_PROXY"] = stack.enter_context(
            neon_local_proxy(temporary, environment))
        for path, suffix, variables, migrated, extra in suites:
            database = f"{prefix}{suffix}"
            admin(f'CREATE DATABASE "{database}"' + (f' TEMPLATE "{template}"' if migrated else ""))
            admin(f"COMMENT ON DATABASE \"{database}\" IS 'forge-disposable-local:{run_id}'")
            owner = f"{server}/{database}"
            application = owner.replace(NEON_LOCAL_OWNER, NEON_LOCAL_APPLICATION_ROLE, 1)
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
    for path in NEON_GUARDED_LIVE_PROVIDER_SUITES:
        print(f"Skipped (live staging Blob provider): {path}", flush=True)
    failed = [path for path, code in results if code]
    print(f"Neon-guarded suites on disposable local PostgreSQL: {len(results) - len(failed)} of {len(results)} files passed.", flush=True)
    for path in failed:
        print(f"Failed: {path}", flush=True)
    return 1 if failed else 0


def main():
    arguments = sys.argv[1:]
    # `--neon-guarded-only [file suffix ...]` narrows a local rerun to the
    # Neon-guarded suites; the gate passes no arguments.
    neon_only = bool(arguments) and arguments[0] == "--neon-guarded-only"
    # Mandatory in the full gate since main fixed the three stale suites
    # (milestone 5's main merge). `FORGE_GATE_NEON_GUARDED=0` skips it, and the
    # run says so. Read before the environment below drops outside variables.
    neon_in_gate = os.environ.get(NEON_GATE_VARIABLE, "1") != "0"
    selected = arguments[1:] if neon_only else []
    for executable in ("initdb", "pg_ctl", "psql", "bun", "node"):
        if not shutil.which(executable):
            print(f"Required local test tool is unavailable: {executable}", file=sys.stderr)
            return 1
    lock = hold_reference_lock()  # noqa: F841 - held until the process exits
    wait_for_free_ports()
    real_bun = shutil.which("bun")
    # The reference suite deliberately supports external fixture opt-ins. Do
    # not accidentally enable those through a developer's shell environment.
    environment = {key: value for key, value in os.environ.items()
                   if key in {"PATH", "HOME", "TMPDIR", "TMP", "TEMP", "LANG", "TZ", "CI"}
                   or key.startswith("LC_")}
    # Vitest otherwise starts available CPUs minus one workers per package.
    # Bound the full gate's pressure on a shared desktop without changing any
    # assertions, timeouts, fixture opt-ins or the ordinary developer command.
    environment["VITEST_MAX_WORKERS"] = "2"
    with tempfile.TemporaryDirectory(prefix="forge-reference-pg-") as temporary_name:
        temporary = Path(temporary_name)
        binaries = temporary / "bin"
        binaries.mkdir()
        # Nested worker-crash tests spawn `bun` themselves. Preserve their
        # exact entry points while disabling Bun's automatic dotenv loading.
        shim = binaries / "bun"
        shim.write_text(f'#!/bin/sh\nexec {shlex.quote(real_bun)} --no-env-file "$@"\n')
        shim.chmod(0o700)
        environment["PATH"] = f'{binaries}{os.pathsep}{environment["PATH"]}'
        environment["FORGE_BUN"] = str(shim)
        if neon_only:
            return run_neon_guarded_suites(temporary, environment, selected)
        with ExitStack() as stack:
            for variable, port, name, user, migrate in FIXTURES:
                environment[variable] = stack.enter_context(
                    fixture(temporary, environment, port, name, user, migrate))
            print("Running every reference suite with jobs, SLA, preference-import, outbox, inbox, recurring and cycle-rollover local fixtures enabled; two Vitest workers per package.", flush=True)
            reference = subprocess.run([str(shim), "run", "test", "--force"],
                                       cwd=ROOT, env=environment).returncode
        if not neon_in_gate:
            print(f"SKIPPED the Neon-guarded suites on disposable local PostgreSQL because {NEON_GATE_VARIABLE}=0. This is not a pass.", flush=True)
            return reference
        neon_guarded = run_neon_guarded_suites(temporary, environment, [])
        return reference or neon_guarded


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as error:
        print(f"Disposable reference PostgreSQL setup failed: {error}", file=sys.stderr)
        if error.stderr:
            print(error.stderr, file=sys.stderr)
        sys.exit(1)
    except RuntimeError as error:
        print(f"Disposable reference PostgreSQL setup failed: {error}", file=sys.stderr)
        sys.exit(1)
    except OSError as error:
        print(f"Disposable reference PostgreSQL target unavailable: {error}", file=sys.stderr)
        sys.exit(1)
