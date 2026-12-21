"""Drive a task through the real HTTP API on the disposable restore VM."""

from http.client import HTTPConnection
import json
from pathlib import Path
import re
import time

ARTIFACT = Path("/var/lib/pug-task/restore-probe")


class TaskProbe:
    def __init__(self, port, credentials, day):
        self.port = port
        self.login = dict(line.split(": ", 1) for line in credentials.decode().splitlines()
                          if line.startswith(("Username: ", "Password: ")))
        # Generate the transcript in the worker. Its full value must never be
        # part of the script saved in the portable task definition.
        self.definition = {
            "name": "restore probe", "user": "pug-task", "interpreter": "sh", "timeout": 1,
            "code": ('set -eu\ntest "$HOME" -ef .\ntest ! -e restore-probe\n'
                     'echo result > restore-probe\nuuid=$(cat /proc/sys/kernel/random/uuid)\n'
                     'echo "pug-restore-$uuid"'),
            "plans": [{"kind": "week", "cron": f"38 4 * * {day % 7}", "enabled": True},
                      {"kind": "daily", "cron": "0 6 * * *", "enabled": False}],
        }
        self.sign_in()
        zone = self.request("tasks")["timezone"]
        saved = self.request("tasks", {"timezone": zone, "task": self.definition})
        self.task = f"tasks/{saved['id']}"

    def sign_in(self):
        self.cookie = ""
        self.request("login", {k.lower(): v for k, v in self.login.items()})

    def request(self, path, data=None, *, expected=200):
        connection = HTTPConnection("127.0.0.1", self.port, timeout=45)
        try:
            headers = {"X-Pug-Request": "1", "Content-Type": "application/json"}
            if self.cookie:
                headers["Cookie"] = self.cookie
            connection.request("GET" if data is None else "POST", "/restore/api/" + path,
                               None if data is None else json.dumps(data), headers)
            response = connection.getresponse()
            body = response.read()
            assert response.status == expected, (path, response.status, body)
            if path == "login":
                self.cookie = response.getheader("Set-Cookie").split(";", 1)[0]
            return None if response.status == 204 else json.loads(body)
        finally:
            connection.close()

    def execute(self):
        task = self.request(self.task)
        assert all(task[key] == value for key, value in self.definition.items())
        assert task["last"] is None and not self.request("tasks/runs")
        assert not ARTIFACT.exists()
        job = self.request(self.task + "/run", {"revision": task["revision"]})
        deadline = time.monotonic() + 30
        while job["status"] == "running" and time.monotonic() < deadline:
            time.sleep(0.2)
            job = self.request(f"tasks/runs/{job['id']}")
        assert job["status"] == "success", job
        self.output = job["output"]
        assert re.fullmatch(r"pug-restore-[0-9a-f-]{36}\n", self.output), job
        assert self.output.strip() not in self.definition["code"]
        assert ARTIFACT.read_bytes() == b"result\n"
        return job["id"]

    def check_local_run(self, run_id):
        assert self.request("session")["username"] == self.login["Username"]
        assert self.request(self.task)["last"]["id"] == run_id
        assert self.request(f"tasks/runs/{run_id}")["output"] == self.output
        assert ARTIFACT.read_bytes() == b"result\n"
