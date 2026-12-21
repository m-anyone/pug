"""Exercise the bundled code in temporary host trees, without touching real devices."""
import unittest
from unittest.mock import Mock

# macOS development hosts may only have the standard library. JSON fixtures are
# also valid YAML. Ubuntu additionally exercises the native YAML parser/generator.
if not yaml:
    parse_yaml = json.loads

    def edit_wifis(data, wifis, name):
        obj = json.loads(data)
        obj["network"]["wifis"] = wifis
        return encode(obj)


if not yaml or not shutil.which("netplan"):
    validate = Mock()


def simulate(*argv, **kwargs):
    if "--root-dir" in argv:
        run_command(*argv, **kwargs)
    else:
        assert argv[:2] == ("netplan", "generate")


run_command, command = command, simulate


class Profiles(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "run").mkdir()
        self.name = "wlan0"
        self.file = self.root / "etc/netplan/50-installer.yaml"
        self.request = dict(action="connect", ssid="guest", password="example-key",
                            security="wpa", hidden=True)

    def read(self):
        return Plan(self.name, self.root)

    def update(self, action, **input):
        plan = self.read()
        edit(plan, dict(action=action, **input))
        commit(plan, plan.changes(), lambda: None)
        return self.read()

    def legacy_profile(self, ssid):
        # Seed a file written by a previous version on this host.
        replace_file(self.read().manual, encode({
            "profiles": {ssid: {"password": "example-key"}},
            "dormant": {self.file.name: {"addresses": ["192.0.2.5/24"]}},
        }))
        return self.read()

    def test_restore_wifi_and_start_fresh(self):
        plan = self.update(**self.request)
        self.assertEqual(plan.saved(None), [dict(id=profile_id("guest"), ssid="guest",
                                                 autoConnect=True, active=False)])
        self.assertNotIn("example-key", str(plan.saved("guest")))
        self.assertEqual(plan.default.stat().st_mode & 0o777, 0o600)
        self.assertTrue(plan.enabled["guest"]["hidden"])
        self.assertFalse(plan.manual.exists() or plan.session.exists())
        plan = self.update("disconnect")
        self.assertEqual(plan.enabled["guest"]["password"], "example-key")
        plan = self.update("forget", id=profile_id("guest"))
        self.assertFalse(plan.saved(None))
        self.assertNotIn(b"example-key", b"".join(plan.original.values()))
        # A second host reflects only its own system profiles.
        target = self.root / "target"
        path = target / "etc/netplan/90-target.yaml"
        replace_file(path, definition("wlan2", {"access-points": {"target": {}}}))
        self.assertEqual(Plan("wlan2", target).saved("target")[0]["ssid"], "target")
        self.assertFalse(Plan(self.name, target).saved(None))

    def test_reject_disable_before_publishing_any_file(self):
        static = {"addresses": ["192.0.2.5/24"], "access-points": {"on": {"password": "12345678"}}}
        original = definition(self.name, static)
        replace_file(self.file, original)
        for request in (dict(self.request, autoConnect=False),
                        dict(action="autoConnect", id=profile_id("on"), enabled=False)):
            plan = self.read()
            with self.assertRaisesRegex(Failure, "config"):
                Runtime.__new__(Runtime).change(plan, request, "on", [])
            self.assertEqual(plan.changes(), {})
            self.assertEqual(self.file.read_bytes(), original)
            self.assertFalse(plan.manual.exists() or plan.session.exists())
            self.assertTrue(self.read().saved("on")[0]["autoConnect"])

    def test_static_configuration_across_files(self):
        static = {"addresses": ["192.0.2.5/24"], "access-points": {"on": {"password": "12345678"}}}
        replace_file(self.file, definition(self.name, static))
        extra = self.file.with_name("80-extra.yaml")
        replace_file(extra, definition(self.name, {"mtu": 1400, "access-points": {"001": {}}}))
        self.update("forget", id=profile_id("on"))
        self.update("forget", id=profile_id("001"))
        restored = self.update("connect", ssid="on", security="wpa", password="12345678", hidden=False)
        self.assertEqual(restored.enabled, static["access-points"])
        self.assertEqual(restored.fragments[self.file.name]["addresses"], static["addresses"])
        self.assertEqual(str(restored.fragments[extra.name]["mtu"]), "1400")
        self.assertEqual(self.read().changes(), {})

    def test_rollback_and_external_edits(self):
        original = definition(self.name, {"dhcp4": True, "access-points": {"home": {}}})
        replace_file(self.file, original)
        plan = self.read()
        edit(plan, self.request)
        with self.assertRaisesRegex(Failure, "association"):
            commit(plan, plan.changes(), lambda: require(False, "association"))
        self.assertEqual(self.file.read_bytes(), original)
        self.file.write_bytes(original + b"\n")
        with self.assertRaisesRegex(Failure, "conflict"):
            commit(plan, plan.changes(), lambda: None)
        self.assertEqual(self.file.read_bytes(), original + b"\n")

    @unittest.skipUnless(yaml, "Ubuntu YAML parser")
    def test_static_and_ethernet_are_preserved(self):
        original = b"""# generated
network:
  version: 2
  wifis:
    wlan0:
      addresses: [192.0.2.5/24]
      access-points:
        '001': {password: '01234567'}
  ethernets:
    eth0:
      dhcp4: true
"""
        replace_file(self.file, original)
        plan = self.update(**self.request)
        self.assertEqual(plan.enabled["001"]["password"], "01234567")
        self.assertTrue(self.file.read_bytes().endswith(b"  ethernets:\n    eth0:\n      dhcp4: true\n"))
        self.assertFalse(self.update("forget", id=profile_id("guest")).changes())

    def test_scan_escapes_security_and_signal(self):
        result = scan_results("heading\n0\t2462\t-65\t[WPA2-PSK-CCMP][ESS]\tCafe\\x20A\n"
                              "1\t5180\t-30\t[SAE][ESS]\tOffice\n"
                              "2\t2462\t-85\t[ESS]\t\n")
        self.assertEqual([point["security"] for point in result], ["wpa", "sae"])
        self.assertEqual(result[0]["ssid"], "Cafe A")
        self.assertEqual(result[0]["signal"], 70)

    def test_connected_fallback_changes_are_scoped(self):
        path = self.root / "wpa-wlan0.conf"
        path.write_text('network={\n  ssid="home"\n  psk="other-key"\n}\n'
                        'network={\n  ssid=P"office\\x20A"\n  psk="test-key"\n}\n')
        queries = []

        def request(query, check=True):
            queries.append(query)
            return "5" if query == "ADD_NETWORK" else "OK"

        device = Supplicant("wlan0")
        device.ask = request
        device.enable_fallback("office A", path)
        self.assertEqual(queries, ["LIST_NETWORKS", "ADD_NETWORK",
                                   'SET_NETWORK 5 ssid P"office\\x20A"', 'SET_NETWORK 5 psk "test-key"',
                                   "ENABLE_NETWORK 5 no-connect"])

    def test_enable_legacy_profile_keeps_current_association(self):
        legacy = self.legacy_profile("guest")
        self.assertFalse(legacy.saved(None)[0]["autoConnect"])
        self.assertEqual(legacy.manual.stat().st_mode & 0o777, 0o600)
        plan = self.update("activate", id=profile_id("guest"))
        self.assertTrue(plan.session.exists())
        # A reboot drops the one-boot file; the saved profile is still available.
        plan.session.unlink()
        self.assertFalse(self.read().enabled)
        plan = self.update("activate", id=profile_id("guest"))
        runtime = Runtime.__new__(Runtime)
        runtime.had_config = True
        runtime.config = Mock()
        runtime.config.is_file.return_value = True
        runtime.wpa = Mock()
        runtime.wpa.network_id.return_value = "3"
        request = dict(action="autoConnect", id=profile_id("guest"), enabled=True)
        runtime.change(plan, request, "guest", [])
        runtime.wpa.ask.assert_called_once_with("SET_NETWORK 3 disabled 0")
        runtime.wpa.reset_mock()
        plan = self.read()
        self.assertTrue(plan.saved("guest")[0]["autoConnect"])
        self.assertEqual(plan.enabled["guest"]["password"], "example-key")
        self.assertEqual(plan.fragments[self.file.name]["addresses"], ["192.0.2.5/24"])
        self.assertFalse(plan.manual.exists() or plan.session.exists())
        runtime.change(plan, request, "guest", [])
        runtime.wpa.ask.assert_not_called()
        runtime.change(plan, dict(action="disconnect"), "guest", [])
        runtime.wpa.ask.assert_called_once_with("DISCONNECT")

    def test_existing_manual_profile_and_adapter_boundaries(self):
        target = self.file.with_name("80-second.yaml")
        replace_file(target, definition("wlan1", {"access-points": {"office": {}}}))
        original = target.read_bytes()
        self.legacy_profile("手动")
        manual = self.update("activate", id=profile_id("手动"))
        self.assertEqual(manual.active_manual, "手动")
        self.assertEqual(target.read_bytes(), original)
        self.assertFalse(self.update("forget", id=profile_id("手动")).saved(None))
        self.assertEqual(Plan("wlan1", self.root).saved(None)[0]["ssid"], "office")
        with self.assertRaisesRegex(Failure, "device"):
            Plan("../other", self.root)
        replace_file(self.file, definition(self.name, {"renderer": "NetworkManager"}))
        with self.assertRaisesRegex(Failure, "owner"):
            self.read()

    def test_match_selectors_preserve_existing_ownership(self):
        mac = "aa:bb:cc:dd:ee:ff"
        replace_file(self.root / "sys/class/net/wlan0/address", mac.encode())
        for selector in ({"name": "wlan*"}, {"macaddress": mac.upper()}, {"driver": "*"}):
            replace_file(self.file, definition("existing", {"match": selector}))
            with self.assertRaisesRegex(Failure, "owner"):
                self.read()
        other = {"match": {"name": "wlan*", "macaddress": "00:11:22:33:44:55"}}
        replace_file(self.file, definition("other", other))
        self.assertFalse(self.read().fragments)


unittest.main()
