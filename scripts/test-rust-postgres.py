#!/usr/bin/env python3
"""Run the entire Rust test suite on a disposable, loopback-only PostgreSQL.

Never reads DATABASE_URL or any application credentials. The reference SQL is
applied in journal order to a fresh local cluster; nothing is provisioned remotely.
"""

import json
import os
from pathlib import Path
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
_run = subprocess.run


def _run_with_file_input(*args, input=None, **kwargs):
    """Feed psql input from a file; piping megabytes of SQL can deadlock under load."""
    if input is None:
        return _run(*args, **kwargs)
    with tempfile.TemporaryFile("w+") as source:
        source.write(input)
        source.seek(0)
        return _run(*args, stdin=source, **kwargs)


subprocess.run = _run_with_file_input


def main():
    for executable in ("initdb", "pg_ctl", "psql", "cargo"):
        if not shutil.which(executable):
            print(f"Required local test tool is unavailable: {executable}", file=sys.stderr)
            return 1
    with tempfile.TemporaryDirectory(prefix="forge-rust-pg-") as directory:
        temporary = Path(directory)
        data = temporary / "data"
        log = temporary / "postgres.log"
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/postgres"
        with log.open("a") as output:
            subprocess.run(["initdb", "-D", str(data), "-A", "trust", "-U", "forge_rust_test", "--no-locale", "--encoding=UTF8"], check=True, stdout=output, stderr=output)
        started = False
        try:
            subprocess.run(["pg_ctl", "-D", str(data), "-l", str(log), "-o", f"-h 127.0.0.1 -p {port} -k {temporary}", "-w", "start"], check=True)
            started = True
            journal = json.loads((ROOT / "apps/forge/drizzle/meta/_journal.json").read_text())
            statements = []
            for entry in journal["entries"]:
                path = ROOT / "apps/forge/drizzle" / f'{entry["tag"]}.sql'
                statements.append("BEGIN;\n" + path.read_text() + "\nCOMMIT;\n")
            result = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection], input="\n".join(statements), text=True, capture_output=True)
            if result.returncode:
                print(result.stderr, file=sys.stderr)
                return result.returncode
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_journal"], check=True, capture_output=True)
            journal_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_journal"
            journal_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", journal_connection], input="\n".join(statements) + "\nSELECT forge_install_recovery_triggers();\nUPDATE recovery_journal_state SET enabled=true WHERE id='singleton';\n", text=True, capture_output=True)
            if journal_setup.returncode:
                print(journal_setup.stderr, file=sys.stderr)
                return journal_setup.returncode
            # Global retention workers must not delete expired lifecycle fixtures
            # while the ordinary acceptance suite is inspecting them.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_retention"], check=True, capture_output=True)
            retention_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_retention"
            retention_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", retention_connection], input="\n".join(statements), text=True, capture_output=True)
            if retention_setup.returncode:
                print(retention_setup.stderr, file=sys.stderr)
                return retention_setup.returncode
            # The agent-file sweeper runs through its real CLI and owns a separate
            # database so global expiry cannot consume another test's bytes.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_agent_retention"], check=True, capture_output=True)
            agent_retention_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_agent_retention"
            agent_retention_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", agent_retention_connection], input="\n".join(statements), text=True, capture_output=True)
            if agent_retention_setup.returncode:
                print(agent_retention_setup.stderr, file=sys.stderr)
                return agent_retention_setup.returncode
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_product_retention"], check=True, capture_output=True)
            product_retention_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_product_retention"
            product_retention_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", product_retention_connection], input="\n".join(statements), text=True, capture_output=True)
            if product_retention_setup.returncode:
                print(product_retention_setup.stderr, file=sys.stderr)
                return product_retention_setup.returncode
            # Global health checks must not observe another test's deliberately
            # failed or stalled jobs while asserting freshness and issue counts.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_health"], check=True, capture_output=True)
            health_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_health"
            health_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", health_connection], input="\n".join(statements), text=True, capture_output=True)
            if health_setup.returncode:
                print(health_setup.stderr, file=sys.stderr)
                return health_setup.returncode
            # Scheduler ticks and the operator scan every workspace. Isolate
            # their acceptance from fixtures deliberately holding queued runs.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_loops"], check=True, capture_output=True)
            loops_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_loops"
            loops_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", loops_connection], input="\n".join(statements), text=True, capture_output=True)
            if loops_setup.returncode:
                print(loops_setup.stderr, file=sys.stderr)
                return loops_setup.returncode
            # Operations diagnostics scan job health and the migration journal
            # globally, and need a Neon-style branch identity on every session.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_operations"], check=True, capture_output=True)
            operations_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_operations"
            operations_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", operations_connection], input="\n".join(statements) + "\nALTER DATABASE forge_rust_operations SET neon.branch_id = 'br-operations-fixture';\n", text=True, capture_output=True)
            if operations_setup.returncode:
                print(operations_setup.stderr, file=sys.stderr)
                return operations_setup.returncode
            # The native runtime owns a private schema and explicit installer.
            # Global call synchronization and summaries own an isolated queue.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_calls"], check=True, capture_output=True)
            calls_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_calls"
            calls_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", calls_connection], input="\n".join(statements), text=True, capture_output=True)
            if calls_setup.returncode:
                print(calls_setup.stderr, file=sys.stderr)
                return calls_setup.returncode
            # Outbox scheduling, inbox delivery, recurring dispatch and cycle
            # rollover scan every workspace; keep them off the shared queue.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_post_baseline"], check=True, capture_output=True)
            post_baseline_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_post_baseline"
            post_baseline_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", post_baseline_connection], input="\n".join(statements), text=True, capture_output=True)
            if post_baseline_setup.returncode:
                print(post_baseline_setup.stderr, file=sys.stderr)
                return post_baseline_setup.returncode
            # Desktop releases allow one promoted row per database; isolate them.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_desktop_releases"], check=True, capture_output=True)
            desktop_releases_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_desktop_releases"
            desktop_releases_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", desktop_releases_connection], input="\n".join(statements), text=True, capture_output=True)
            if desktop_releases_setup.returncode:
                print(desktop_releases_setup.stderr, file=sys.stderr)
                return desktop_releases_setup.returncode
            # The EVE conversation import scans threads; give it its own app schema.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_eve_import"], check=True, capture_output=True)
            eve_import_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_eve_import"
            eve_import_setup = subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", eve_import_connection], input="\n".join(statements), text=True, capture_output=True)
            if eve_import_setup.returncode:
                print(eve_import_setup.stderr, file=sys.stderr)
                return eve_import_setup.returncode
            # Keep its journal tests independent of the reference app's schema.
            subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "--dbname", connection, "-c", "CREATE DATABASE forge_rust_runtime"], check=True, capture_output=True)
            runtime_connection = f"postgresql://forge_rust_test@127.0.0.1:{port}/forge_rust_runtime"
            print(f'Applied all {len(statements)} reference migrations to disposable local PostgreSQL.', flush=True)
            environment = os.environ.copy()
            if sys.platform == "darwin":
                # SDK construction initializes TLS even for our loopback HTTP
                # fixtures. macOS trust-settings reads can transiently return no
                # roots, which Smithy treats as a panic. Pin a checked copy of the
                # system PEM bundle for this isolated run; never disable TLS
                # verification or change production client configuration.
                system_roots = Path(ssl.get_default_verify_paths().openssl_cafile)
                roots = temporary / "system-ca-roots.pem"
                roots.write_bytes(system_roots.read_bytes())
                context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
                context.load_verify_locations(cafile=str(roots))
                if not context.get_ca_certs():
                    raise RuntimeError("The local test trust bundle contains no CA certificates")
                environment["SSL_CERT_FILE"] = str(roots)
                environment.pop("SSL_CERT_DIR", None)
                print("Using a verified system PEM trust bundle for local SDK construction.", flush=True)
            environment["FORGE_FEATURE_INITIATIVES"] = "true"
            environment["FORGE_FEATURE_SAVED_VIEWS"] = "true"
            environment["FORGE_PERSONAL_PREFERENCE_SYNC_ENABLED"] = "true"
            environment["FORGE_PERSON_NAME_FORMATTING_ENABLED"] = "true"
            environment["FORGE_SHARED_DOCUMENTS_ENABLED"] = "true"
            environment["FORGE_TEAM_RESOURCES_ENABLED"] = "true"
            environment["FORGE_LOOPS_ENABLED"] = "true"
            environment["FORGE_RUST_RUNTIME_TEST_DATABASE_URL"] = runtime_connection
            environment["FORGE_RUST_TEST_DATABASE_URL"] = connection
            environment["FORGE_RUST_JOURNAL_TEST_DATABASE_URL"] = journal_connection
            environment["FORGE_RUST_RETENTION_TEST_DATABASE_URL"] = retention_connection
            environment["FORGE_RUST_AGENT_RETENTION_TEST_DATABASE_URL"] = agent_retention_connection
            environment["FORGE_RUST_PRODUCT_RETENTION_TEST_DATABASE_URL"] = product_retention_connection
            environment["FORGE_RUST_HEALTH_TEST_DATABASE_URL"] = health_connection
            environment["FORGE_RUST_LOOPS_TEST_DATABASE_URL"] = loops_connection
            environment["FORGE_RUST_CALLS_TEST_DATABASE_URL"] = calls_connection
            environment["FORGE_RUST_OPERATIONS_TEST_DATABASE_URL"] = operations_connection
            environment["FORGE_RUST_POST_BASELINE_TEST_DATABASE_URL"] = post_baseline_connection
            environment["FORGE_RUST_DESKTOP_RELEASES_TEST_DATABASE_URL"] = desktop_releases_connection
            environment["FORGE_RUST_EVE_IMPORT_TEST_DATABASE_URL"] = eve_import_connection
            # Extra arguments (for example `-p forge-server --test authentication
            # change_email`) narrow a local rerun; the gate passes none.
            return subprocess.run(["cargo", "test", "--workspace", "--locked", "--no-fail-fast", *sys.argv[1:]], cwd=ROOT, env=environment).returncode
        finally:
            if started:
                subprocess.run(["pg_ctl", "-D", str(data), "-m", "fast", "-w", "stop"], check=True)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as error:
        print(f"Local PostgreSQL test setup failed: {error}", file=sys.stderr)
        sys.exit(1)
