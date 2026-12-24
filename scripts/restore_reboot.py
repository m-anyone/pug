"""Exercise the retired timer and the portable reboot preset on a disposable VM."""

import json
import os
from pathlib import Path
import subprocess

UNITS = Path("/etc/systemd/system")
TIMER = "pug-reboot.timer"
REBOOT = "pug-reboot.service"
WANTS = UNITS / "timers.target.wants" / TIMER
LEGACY = Path("/opt/pug/data/reboot.json")


def seed_legacy(day):
    # Keep the active event several days away. The fixture service is inert
    # even if the VM's clock jumps during the drill.
    weekday = ("Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun")[day - 1]
    header = "# Managed by Pug. Edit schedules in the panel.\n"
    (UNITS / REBOOT).write_text(header + "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n")
    (UNITS / TIMER).write_text(
        header + f"[Timer]\nOnCalendar={weekday} *-*-* 04:37:00\nUnit={REBOOT}\n"
        "AccuracySec=1s\nPersistent=false\n[Install]\nWantedBy=timers.target\n")
    subprocess.run(["systemctl", "enable", "--now", TIMER], check=True)
    subprocess.run(["systemctl", "is-active", "--quiet", TIMER], check=True)
    assert WANTS.is_symlink()
    LEGACY.write_text(json.dumps([
        {"time": "04:37", "days": [day], "enabled": True},
        {"time": "05:12", "days": list(range(1, 8)), "enabled": False},
    ]))


class RebootProbe:
    def __init__(self, probe, day):
        self.request = probe.request
        self.day = day % 7
        self.migrated = {
            "name": "重启主机", "action": "reboot",
            "plans": [{"kind": "week", "cron": f"37 4 * * {self.day}", "enabled": True},
                      {"kind": "daily", "cron": "12 5 * * *", "enabled": False}],
        }
        saved, = self.presets()
        self.expected = {saved["id"]: self.migrated}
        self.deleted = None
        self.check()
        # Removing files alone can leave a live timer loaded in systemd.
        for unit in (TIMER, REBOOT):
            state = subprocess.run(["systemctl", "show", "-p", "LoadState", "--value", unit],
                                   stdout=subprocess.PIPE)
            assert state.stdout.strip() == b"not-found", (unit, state.stdout)

    def presets(self):
        return [task for task in self.request("tasks")["tasks"] if task.get("action") == "reboot"]

    def check(self, *, disarmed=False):
        assert not any(os.path.lexists(p) for p in [LEGACY, UNITS / TIMER, UNITS / REBOOT, WANTS])
        tasks = self.presets()
        assert sorted(row["id"] for row in tasks) == sorted(self.expected), tasks
        for row in tasks:
            task_id = row["id"]
            detail = self.request(f"tasks/{task_id}")
            assert detail == row, row
            assert {"code", "user", "interpreter", "timeout"}.isdisjoint(detail), detail
            expected = self.expected[task_id]
            if disarmed:
                expected = {**expected, "plans": [{**p, "enabled": False} for p in expected["plans"]]}
            assert all(detail[k] == v for k, v in expected.items()), detail
            assert len(detail["next"]) == (3 if any(p["enabled"] for p in expected["plans"]) else 0)
            assert detail["last"] is None
        if self.deleted is not None:
            self.request(f"tasks/{self.deleted}", expected=404)

    def edit(self):
        task, = self.presets()
        zone = task["timezone"]
        updated = {**self.migrated, "name": "每周重启",
                   "plans": [{**self.migrated["plans"][0], "enabled": False},
                             {"kind": "week", "cron": f"19 5 * * {(self.day + 1) % 7}", "enabled": True}]}
        saved = self.request(f"tasks/{task['id']}", {"timezone": zone, "task": updated,
                             "revision": task["revision"]}, method="PUT")
        assert saved["revision"] != task["revision"]
        self.expected[task["id"]] = updated
        # Restore both an edited schedule and a newly created manual preset.
        manual = {"name": "手动重启", "action": "reboot", "plans": []}
        saved = self.request("tasks", {"timezone": zone, "task": manual})
        self.expected[saved["id"]] = manual
        temp = self.request("tasks", {"timezone": zone, "task": {**manual, "name": "临时重启"}})
        self.deleted = temp["id"]
        self.request(f"tasks/{self.deleted}/delete", {"revision": temp["revision"]}, expected=204)
        self.check()
