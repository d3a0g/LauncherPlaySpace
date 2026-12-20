"""Run with PlaySpace Analytics' venv and backend as cwd. No external service."""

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


def run(binary: Path) -> None:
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
        # Count application body bytes only. Do not retain headers, URLs or content.
        posts: list[int] = []
        before_delete: list[int] = []

        async def measured(scope, receive, send):
            if scope["type"] != "http":
                return await app(scope, receive, send)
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
                measured, access_log=False, log_level="warning", proxy_headers=False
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
    run(Path(sys.argv[1]).resolve())
