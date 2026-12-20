"""Run with a disposable PostgreSQL server: python3 tests/upgrade.py POSTGRES_URL.

Requires psql, pg_dump, and debug binaries from `cargo build --bins`.
The supplied URL must point to an existing database as a user that can create
databases and install pgcrypto. This test creates and drops its own databases.
"""

import base64
import contextlib
import hashlib
import http.client
import io
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time
from urllib.parse import parse_qs, urlencode, urlsplit
import uuid
import zipfile


ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "target/debug/papyrd"
INGEST = ROOT / "target/debug/ingest"
SCRIPTS = sorted((ROOT / "migrations").glob("*.sql"))
WRAPPERS = sorted((ROOT / "database/migrations").glob("*.rs"))
LEGACY_USER = "00000000-0000-4000-8000-000000000001"


def epub(identifier):
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        archive.writestr("mimetype", "application/epub+zip")
        archive.writestr("META-INF/container.xml",
                         '<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>')
        archive.writestr("book.opf", f"""
            <package xmlns:dc="http://purl.org/dc/elements/1.1/" version="3.0">
              <metadata>
                <dc:identifier>urn:test:{identifier}</dc:identifier>
                <dc:title>Fixture {identifier}</dc:title>
                <dc:creator>Test Author</dc:creator>
              </metadata>
              <manifest>
                <item id="cover" href="cover.png" media-type="image/png" properties="cover-image"/>
              </manifest>
            </package>
        """)
        archive.writestr("cover.png", b"\x89PNG\r\n\x1a\nminimal-png-probe")
    return buffer.getvalue()


def run(*args, **kwargs):
    return subprocess.run(args, check=True, text=True, capture_output=True, **kwargs).stdout


def sql(url, statement):
    return run("psql", "-XAtq", "-v", "ON_ERROR_STOP=1", url, input=statement).strip()


def schema(url):
    dump = run(
        "pg_dump", "--schema-only", "--no-owner", "--no-privileges",
        "--exclude-table=public.migrations", "--exclude-table=public.migrations_id_seq",
        "--exclude-table=public._sqlx_migrations", url,
    )
    return "\n".join(
        line for line in dump.splitlines()
        if line and not line.startswith(("--", "\\restrict", "\\unrestrict"))
    )


def app_env(url, directory):
    return dict(
        os.environ,
        DATABASE_URL=url,
        PAPYRD_SESSION_SECRET="upgrade-test-secret",
        PAPYRD_LOCAL_DEV="enable-unsafe-development-environment",
        PAPYRD_DISABLE_SIGNUP_AFTER_FIRST_USER="true",
        PAPYRD_STORAGE_ROOT=str(directory / "storage"),
        PAPYRD_INGEST_ROOT=str(directory / "inbox"),
    )


def migrate(env, fails_with=None):
    result = subprocess.run(
        [APP, "migrate", "--force"], cwd=ROOT, env=env, text=True, capture_output=True, timeout=30
    )
    output = result.stdout + result.stderr
    if fails_with:
        assert result.returncode != 0 and fails_with in output, output
    else:
        assert result.returncode == 0, output
    return output


def seed_legacy(url, count):
    sql(url, """
        create table _sqlx_migrations (
            version bigint primary key, description text not null,
            installed_on timestamptz not null default now(), success boolean not null,
            checksum bytea not null, execution_time bigint not null
        )
    """)
    for index, script in enumerate(SCRIPTS[:count], start=1):
        version, name = script.stem.split("_", 1)
        original = script.read_bytes()
        checksum = hashlib.sha384(original).hexdigest()
        sql(url, f"""
            begin;
            {original.decode()}
            insert into _sqlx_migrations (version, description, success, checksum, execution_time)
            values ({version}, '{name.replace('_', ' ')}', true, decode('{checksum}', 'hex'), 0);
            commit;
        """)
        if index == 3:
            sql(url, f"""
                insert into users (id, username, normalized_username, password_hash)
                values ('{LEGACY_USER}', 'Legacy', 'legacy', 'existing hash');
                insert into reading_progress (user_id, document, progress, percentage, device)
                values ('{LEGACY_USER}', 'legacy-document', 'page-3', 0.5, 'legacy-device');
            """)


def history(url):
    return sql(url, "select * from _sqlx_migrations order by version")


def wait_until(check, proc, log, timeout=20):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline and proc.poll() is None:
        if check():
            return
        time.sleep(0.1)
    raise AssertionError(f"Process did not become ready ({proc.poll()}):\n{log.read_text()}")


@contextlib.contextmanager
def process(binary, env, log):
    with log.open("w") as stream, subprocess.Popen(
        [binary], cwd=ROOT, env=env, stdout=stream, stderr=subprocess.STDOUT
    ) as proc:
        try:
            yield proc
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
                raise


def request(port, method, path, status, body=None, headers=None):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        conn.request(method, path, body, headers or {})
        response = conn.getresponse()
        payload = response.read()
        assert response.status == status, (method, path, response.status, payload[:1000])
        return response.headers, payload
    finally:
        conn.close()


@contextlib.contextmanager
def web(env, directory):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    log = directory / "web.log"
    with process(APP, dict(env, PAPYRD_BIND_ADDRESS=f"127.0.0.1:{port}"), log) as proc:
        def healthy():
            try:
                headers, body = request(port, "GET", "/healthcheck", 200)
                return headers["Content-Type"] == "application/vnd.koreader.v1+json" and json.loads(body) == {"state": "OK"}
            except ConnectionRefusedError:
                return False

        wait_until(healthy, proc, log)
        yield port


def exercise_http(env, directory):
    url = env["DATABASE_URL"]
    form = {"Content-Type": "application/x-www-form-urlencoded"}
    with web(env, directory) as port:
        request(port, "HEAD", "/static/app.css", 200)
        headers, _ = request(port, "OPTIONS", "/syncs/progress", 200, headers={
            "Origin": "http://reader.example",
            "Access-Control-Request-Method": "PUT",
            "Access-Control-Request-Headers": "content-type",
        })
        assert headers["Access-Control-Allow-Origin"] == "*"
        request(port, "GET", "/", 303)
        headers, _ = request(port, "POST", "/signup", 303, "username=Reader&password=UpgradeTest", form)
        cookie = {"Cookie": headers["Set-Cookie"].split(";", 1)[0]}
        request(port, "POST", "/signin", 303, "username=Reader&password=UpgradeTest", form)
        request(port, "GET", "/books", 200, headers=cookie)
        request(port, "GET", "/admin/users", 200, headers=cookie)
        request(port, "GET", "/authors", 200, headers=cookie)
        headers, _ = request(port, "GET", "/opds", 401)
        assert headers["WWW-Authenticate"] == 'Basic realm="Papyrd"'

        basic = {"Authorization": "Basic " + base64.b64encode(b"Reader:UpgradeTest").decode()}
        for path, media_type in (("/opds/publications", "application/opds+json"),
                                 ("/opdsv1/publications", "application/atom+xml")):
            headers, _ = request(port, "GET", path, 200, headers=basic)
            assert headers["Content-Type"].startswith(media_type)

        sync = {
            "X-Auth-User": "Reader",
            "X-Auth-Key": hashlib.md5(b"UpgradeTest").hexdigest(),
            "Content-Type": "application/vnd.koreader.v1+json",
        }
        request(port, "GET", "/users/auth", 200, headers=sync)
        for progress in ("page-1", "page-2"):
            request(port, "PUT", "/syncs/progress", 200, json.dumps({
                "document": "test-document", "progress": progress, "percentage": 0.25, "device": "reader",
            }), sync)
        _, body = request(port, "GET", "/syncs/progress/test-document", 200, headers=sync)
        assert json.loads(body)["progress"] == "page-2"
        assert sql(url, """
            select password_hash like '$argon2%' and kosync_userkey_hash like '$argon2%'
            from users where normalized_username = 'reader'
        """) == "t"

        # Seed the next release's hash format without enabling it on signup.
        sql(url, """
            insert into users (username, normalized_username, password_hash, kosync_userkey_hash)
            values ('BcryptReader', 'bcryptreader',
                    crypt(repeat('b', 72), gen_salt('bf', 4)),
                    crypt(md5(repeat('b', 72)), gen_salt('bf', 4)))
        """)
        bcrypt_password = "b" * 72
        request(port, "POST", "/signin", 303, urlencode({
            "username": "BcryptReader", "password": bcrypt_password,
        }), form)
        headers, _ = request(port, "POST", "/signin", 200, urlencode({
            "username": "BcryptReader", "password": bcrypt_password + "extra",
        }), form)
        assert headers["Set-Cookie"] is None
        bcrypt_basic = base64.b64encode(f"BcryptReader:{bcrypt_password}".encode()).decode()
        request(port, "GET", "/opds", 200, headers={"Authorization": f"Basic {bcrypt_basic}"})
        request(port, "GET", "/users/auth", 200, headers={
            "X-Auth-User": "BcryptReader",
            "X-Auth-Key": hashlib.md5(bcrypt_password.encode()).hexdigest(),
        })
        request(port, "GET", "/users/auth", 401, headers={
            "X-Auth-User": "BcryptReader",
            "X-Auth-Key": hashlib.md5(b"incorrect").hexdigest(),
        })

        request(port, "POST", "/admin/invites", 303, "note=Upgrade+invite", cookie | form)
        _, body = request(port, "GET", "/admin/invites", 200, headers=cookie)
        assert b"Upgrade invite" in body
        key = re.search(rb"/signup\?invite=([0-9a-f]{32})", body)[1].decode()
        request(port, "POST", "/signup", 303, f"username=Guest&password=UpgradeTest&invite={key}", form)
        request(port, "POST", "/signup", 403, f"username=Replay&password=UpgradeTest&invite={key}", form)

        request(port, "POST", "/admin/invites", 303, "note=Revoke+this+invite", cookie | form)
        invite_id, revoked_key = sql(url, """
            select id, invite_key from signup_invites where note = 'Revoke this invite'
        """).split("|")
        request(port, "POST", f"/admin/invites/{invite_id}/expire", 303, headers=cookie)
        assert sql(url, f"select revoked_at is not null from signup_invites where id = '{invite_id}'") == "t"
        _, body = request(port, "GET", "/admin/invites", 200, headers=cookie)
        assert revoked_key.encode() not in body
        request(port, "POST", "/signup", 403,
                f"username=Revoked&password=UpgradeTest&invite={revoked_key}", form)

        guest = sql(url, "select id from users where normalized_username = 'guest'")
        request(port, "POST", f"/admin/users/{guest}/permissions", 303,
                "permissions=publication.upload", cookie | form)
        assert sql(url, f"select permission from user_permissions where user_id = '{guest}'") == "publication.upload"
        request(port, "POST", f"/admin/users/{guest}/permissions", 303, "", cookie | form)
        assert sql(url, f"select count(*) from user_permissions where user_id = '{guest}'") == "0"

        boundary = "papyrd-test-boundary"
        book = epub("upload")
        padding = (
            f'--{boundary}\r\nContent-Disposition: form-data; name="padding"\r\n\r\n'.encode()
            + b"x" * (17 * 1024 * 1024) + b"\r\n"
        )
        upload = (
            f'--{boundary}\r\nContent-Disposition: form-data; name="epub"; filename="Book.epub"\r\n'
            "Content-Type: application/epub+zip\r\n\r\n"
        ).encode() + book + f"\r\n--{boundary}--\r\n".encode()
        _, body = request(port, "POST", "/upload", 200, padding + upload, cookie | {
            "Content-Type": f"multipart/form-data; boundary={boundary}",
        })
        assert b"Added to the catalog." in body
        pub_id = sql(url, "select id from publications")
        _, body = request(port, "GET", "/opds/authors", 200, headers=basic)
        assert b"Test Author" in body
        _, body = request(port, "GET", "/opdsv1/authors/test%20author", 200, headers=basic)
        assert b"Fixture upload" in body
        request(port, "GET", f"/books/{pub_id}", 200, headers=cookie)
        request(port, "GET", f"/books/{pub_id}/cover", 200, headers=basic)
        headers, body = request(port, "GET", f"/books/{pub_id}/download", 200, headers=basic)
        assert body == book and headers["Content-Type"] == "application/epub+zip"
        assert headers["Content-Disposition"] == 'attachment; filename="Book.epub"'
        asset_paths = sql(url, "select storage_path from assets").splitlines()
        request(port, "POST", f"/books/{pub_id}/delete", 303, headers=cookie)
        assert sql(url, "select count(*) from publications") == "0"
        assert sql(url, "select count(*) from contributors") == "0"
        assert all(not (directory / "storage" / "media" / path).exists() for path in asset_paths)
    print("HTTP contracts: session, invites, permissions, upload, downloads, OPDS v1/v2 and Kosync")


def main(server_url, directory):
    databases = []
    server = urlsplit(server_url)
    assert not {"dbname", "service"} & parse_qs(server.query).keys(), "Use an explicit database path"

    def database(label):
        name = f"papyrd_test_{label}_{uuid.uuid4().hex[:8]}"
        sql(server_url, f"create database {name}")
        databases.append(name)
        return server._replace(path=f"/{name}").geturl()

    try:
        fresh = database("fresh")
        env = app_env(fresh, directory)
        with web(env, directory):
            assert sql(fresh, "select to_regclass('migrations')") == ""
            assert sql(fresh, "select to_regclass('users')") == ""
        migrate(env)
        assert sql(fresh, f"select count(*) = {len(WRAPPERS)} from migrations") == "t"
        assert sql(fresh, "select to_regclass('_sqlx_migrations')") == ""
        expected_schema = schema(fresh)

        scoped = database("scoped")
        sql(scoped, "create schema private")
        scoped_url = urlsplit(scoped)
        query = urlencode({"options[search_path]": "private"})
        if scoped_url.query:
            query = f"{scoped_url.query}&{query}"
        migrate(app_env(scoped_url._replace(query=query).geturl(), directory))
        assert sql(scoped, "select to_regclass('private.users')") == "private.users"
        assert sql(scoped, "select to_regclass('public.users')") == ""

        for label, versions, permission_count in (("latest", 6, 3), ("older", 3, 4)):
            url = database(label)
            seed_legacy(url, versions)
            if label == "latest":
                sql(url, "delete from user_permissions where permission = 'user.invites.create'")
            snapshot = history(url)
            migrate(app_env(url, directory))
            assert schema(url) == expected_schema
            assert history(url) == snapshot
            assert sql(url, f"select password_hash from users where id = '{LEGACY_USER}'") == "existing hash"
            assert sql(url, "select progress from reading_progress where document = 'legacy-document'") == "page-3"
            assert sql(url, "select count(*) from user_permissions") == str(permission_count)
            sql(url, "delete from user_permissions")
            assert "No pending migrations" in migrate(app_env(url, directory))
            assert sql(url, "select count(*) from user_permissions") == "0"
        print("Fresh, 1.0.0 and alpha-6 schemas match; records and history preserved; no repeated backfills")

        invalid = database("invalid")
        seed_legacy(invalid, 3)
        version = SCRIPTS[0].stem.split("_", 1)[0]
        invalid_env = app_env(invalid, directory)
        sql(invalid, f"update _sqlx_migrations set success = false where version = {version}")
        migrate(invalid_env, "was unsuccessful")
        sql(invalid, f"update _sqlx_migrations set success = true, checksum = '\\x00' where version = {version}")
        migrate(invalid_env, "checksum mismatch")
        sql(invalid, f"update _sqlx_migrations set version = 900001 where version = {version}")
        migrate(invalid_env, "Unknown SQLx migration 900001")
        sql(invalid, "alter table _sqlx_migrations rename to saved_sqlx_history")
        migrate(invalid_env, "Missing _sqlx_migrations history for existing Papyrd table users")
        assert sql(invalid, "select count(*) from migrations") == "0"

        retry = database("retry")
        seed_legacy(retry, 3)
        snapshot = history(retry)
        sql(retry, "create index signup_invites_used_by_user_id_idx on users (id)")
        migrate(app_env(retry, directory), "signup_invites_used_by_user_id_idx")
        assert sql(retry, "select to_regclass('signup_invites')") == ""
        assert sql(retry, "select count(*) from user_permissions") == "3"
        sql(retry, "drop index signup_invites_used_by_user_id_idx")
        migrate(app_env(retry, directory))
        assert schema(retry) == expected_schema
        assert sql(retry, "select count(*) from user_permissions") == "4"
        assert history(retry) == snapshot
        print("Invalid history blocked and partial migration rolled back; restart recovered")

        gate = database("gate")
        seed_legacy(gate, len(SCRIPTS))
        gate_env = app_env(gate, directory)
        inbox = Path(gate_env["PAPYRD_INGEST_ROOT"])
        inbox.mkdir()
        (inbox / "backlog.epub").write_bytes(epub("backlog"))
        log = directory / "worker.log"
        with process(INGEST, gate_env, log) as proc:
            wait_until(lambda: "migration(s) pending" in log.read_text(), proc, log)
            assert sql(gate, "select to_regclass('migrations')") == ""
            assert (inbox / "backlog.epub").is_file() and not (inbox / "failed").exists()
            assert not Path(gate_env["PAPYRD_STORAGE_ROOT"], "media", "epubs").exists()
        assert proc.returncode == 0

        migrate(gate_env)
        sql(gate, f"delete from migrations where migration = '{WRAPPERS[1].stem}'")
        with process(INGEST, gate_env, log) as proc:
            wait_until(lambda: "1 migration(s) pending" in log.read_text(), proc, log)
            (inbox / "queued.epub").write_bytes(epub("queued"))
            assert sql(gate, "select count(*) from publications") == "0"
            assert sorted(p.name for p in inbox.iterdir()) == ["backlog.epub", "queued.epub"]
            migrate(gate_env)
            wait_until(lambda: sorted(p.name for p in inbox.iterdir()) == ["failed"], proc, log)
            assert sql(gate, "select count(*) from publications") == "2"
            assert log.read_text().count("ingest succeeded") == 2
        assert proc.returncode == 0
        print("Ingest remained read-only with missing history and a history gap, then imported each file once")

        exercise_http(env, directory)
    finally:
        for name in databases:
            sql(server_url, f"drop database {name} with (force)")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="papyrd-upgrade-") as path:
        main(sys.argv[1], Path(path))
