"""Run with PlaySpace Analytics' venv and backend as cwd. No external service.

python path/to/fastapi_e2e.py <Rust test executable> [--https]
HTTPS uses a temporary CA and an IP-only server certificate, never system trust.
"""

import argparse
import os
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import uvicorn
from alembic import command
from alembic.config import Config
from argon2 import PasswordHasher


def loopback_tls(root: Path) -> dict[str, str]:
    from datetime import UTC, datetime, timedelta
    from ipaddress import ip_address

    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import ec
    from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID

    # The issuer key never leaves memory. All files are unique to this run.
    issuer = ec.generate_private_key(ec.SECP256R1())
    server = ec.generate_private_key(ec.SECP256R1())
    ca = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "PlaySpace local test CA")])
    now = datetime.now(UTC)

    def certificate(name, key, *, is_ca):
        return (
            x509.CertificateBuilder()
            .subject_name(name)
            .issuer_name(ca)
            .public_key(key.public_key())
            .serial_number(x509.random_serial_number())
            .not_valid_before(now - timedelta(minutes=5))
            .not_valid_after(now + timedelta(minutes=30))
            .add_extension(
                x509.BasicConstraints(ca=is_ca, path_length=0 if is_ca else None),
                critical=True,
            )
        )

    root_cert = certificate(ca, issuer, is_ca=True).sign(issuer, hashes.SHA256())
    leaf = (
        certificate(
            x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "Loopback test only")]),
            server,
            is_ca=False,
        )
        .add_extension(
            x509.SubjectAlternativeName([x509.IPAddress(ip_address("127.0.0.1"))]),
            critical=False,
        )
        .add_extension(
            x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), critical=False
        )
        .sign(issuer, hashes.SHA256())
    )
    pem = serialization.Encoding.PEM
    (root / "ca.pem").write_bytes(root_cert.public_bytes(pem))
    (root / "server.pem").write_bytes(leaf.public_bytes(pem))
    (root / "server.key").write_bytes(
        server.private_bytes(
            pem, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()
        )
    )
    return {
        "ssl_keyfile": str(root / "server.key"),
        "ssl_certfile": str(root / "server.pem"),
    }


def run(binary: Path, https: bool) -> None:
    with (
        tempfile.TemporaryDirectory(prefix="ps-native-fastapi-") as tmp,
        socket.socket() as sock,
    ):
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
        assert port > 1024 and port not in (8841, 8842, 8843)
        os.environ.update(
            ENVIRONMENT="test",
            DATA_DIR=tmp,
            ADMIN_USERNAME="synthetic",
            TELEGRAM_BOT_TOKEN="",
            PLAYSPACE_TELEGRAM_ENABLED="0",
            ADMIN_PASSWORD_HASH=PasswordHasher().hash(secrets.token_hex(18)),
            APP_SECRET=secrets.token_hex(32),
            PUBLIC_ORIGIN=f"https://127.0.0.1:{port}",
        )
        sys.path.insert(0, str(Path.cwd()))
        from app.config import DB_PATH, ENV
        from app.db import engine
        from app.main import app

        assert DB_PATH.parent == Path(tmp).resolve() and ENV == "test"
        command.upgrade(Config("alembic.ini"), "head")
        tls = loopback_tls(Path(tmp)) if https else {}
        # Count application body bytes only. Do not retain headers, URLs or content.
        posts: list[int] = []
        before_delete: list[int] = []
        redirects: list[int] = []
        unexpected = 0

        async def measured(scope, receive, send):
            nonlocal unexpected
            if scope["type"] != "http":
                return await app(scope, receive, send)
            if scope["scheme"] != ("https" if https else "http"):
                unexpected += 1
            if scope["path"].startswith("/redirect-probe/"):
                code = 307 if scope["method"] == "POST" else 308
                redirects.append(code)
                await send(
                    {
                        "type": "http.response.start",
                        "status": code,
                        "headers": [(b"location", b"/unexpected-follow/")],
                    }
                )
                return await send({"type": "http.response.body", "body": b""})
            if not scope["path"].startswith("/api/v1/") or scope["method"] not in (
                "POST",
                "DELETE",
            ):
                unexpected += 1
                await send(
                    {"type": "http.response.start", "status": 400, "headers": []}
                )
                return await send({"type": "http.response.body", "body": b""})
            if scope["method"] == "DELETE":
                with engine.connect() as c:
                    before_delete.append(
                        c.exec_driver_sql("SELECT count(*) FROM events").scalar_one()
                    )
                return await app(scope, receive, send)
            assert scope["method"] == "POST"
            posts.append(0)
            index = len(posts) - 1

            async def count_body():
                msg = await receive()
                posts[index] += len(msg.get("body", b""))
                return msg

            return await app(scope, count_body, send)

        server = uvicorn.Server(
            uvicorn.Config(
                measured,
                access_log=False,
                log_level="warning",
                proxy_headers=False,
                **tls,
            )
        )
        thread = threading.Thread(
            target=server.run, kwargs={"sockets": [sock]}, daemon=True
        )
        thread.start()
        try:
            until = time.monotonic() + 15
            while not server.started and time.monotonic() < until:
                time.sleep(0.05)
            assert server.started
            child = dict(os.environ)
            for key in ("APP_SECRET", "ADMIN_PASSWORD_HASH", "ADMIN_USERNAME"):
                child.pop(key, None)
            child["PLAYSPACE_TEST_INGEST_PORT"] = str(port)
            child.pop("PLAYSPACE_TEST_INGEST_CA", None)
            if https:
                child["PLAYSPACE_TEST_INGEST_CA"] = str(Path(tmp) / "ca.pem")
            subprocess.run(
                [
                    str(binary),
                    "--ignored",
                    "--exact",
                    "analytics::tests::fastapi_end_to_end",
                    "--nocapture",
                ],
                env=child,
                check=True,
                timeout=60,
            )
            with engine.connect() as c:
                assert unexpected == 0
                assert redirects == ([307, 308] if https else [])
                if https:
                    print(
                        "HTTPS via IPv4 SAN 127.0.0.1, POST 307 and DELETE 308 not followed"
                    )
                # Two repeated batches, five split probes, two conflicts
                # and one replay after DELETE.
                assert before_delete == [43] and len(posts) == 12
                assert posts[0] == posts[1] == posts[-1] and posts[2] == posts[3]
                print("Unique POST bodies (bytes, no headers/TLS):", posts[0], posts[2])
                print("Before DELETE: 41 unique events + 2 valid neighbours, 43 total")
                rows = [
                    c.exec_driver_sql("SELECT count(*) FROM " + name).scalar_one()
                    for name in ("installations", "events", "revocations")
                ]
                assert rows == [0, 0, 1], rows
                print("After DELETE: 0 installations, 0 events, 1 tombstone")
        finally:
            server.should_exit = True
            thread.join(10)
            engine.dispose()
            if thread.is_alive():
                raise RuntimeError("local test service did not shut down")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--https", action="store_true")
    args = parser.parse_args()
    run(args.binary.resolve(), args.https)
