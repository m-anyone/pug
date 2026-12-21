"""Map one physical networkd device to its persistent and one-boot Wi-Fi profiles."""
from copy import deepcopy
from fnmatch import fnmatchcase


def encode(data):
    # JSON is a YAML subset. Use double-quoted strings even for numeric SSIDs.
    return (json.dumps(data, ensure_ascii=False, indent=2) + "\n").encode()


def definition(name, section):
    return encode({"network": {"version": 2, "wifis": {name: section}}})


def merge(values, extra):
    for key, value in extra.items():
        if isinstance(value, dict):
            merge(values.setdefault(key, {}), value)
        elif isinstance(value, list):
            values.setdefault(key, []).extend(value)
        else:
            values[key] = value


def profile_id(ssid):
    return ssid.encode().hex()


def matches_adapter(root, name, section):
    # A logical ID can own the device under a different name. Match all
    # specified fields and defer to the owner when a selector is ambiguous.
    if section.get("set-name") == name:
        return True
    match = section.get("match")
    if match is None or not fnmatchcase(name, match.get("name", "*")):
        return False
    interface = root / "sys/class/net" / name
    if "macaddress" in match:
        paths = (interface / "address", interface / "perm_address")
        macs = {p.read_text().strip().lower() for p in paths if p.is_file()}
        if macs and match["macaddress"].lower() not in macs:
            return False
    if "driver" in match:
        driver = interface / "device/driver"
        patterns = match["driver"]
        if isinstance(patterns, str):
            patterns = [patterns]
        if driver.exists() and not any(fnmatchcase(driver.resolve().name, p) for p in patterns):
            return False
    return True


class Plan:
    def __init__(self, name, root=Path("/")):
        require(re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_.-]{0,14}", name), "device")
        self.name = name
        self.root = root
        self.directory = root / "etc/netplan"
        self.default = self.directory / f"90-pug-{name}.yaml"
        self.manual = self.default.with_suffix(".manual")
        self.session = root / f"run/netplan/99-pug-{name}.yaml"
        self.original = sources(root)
        self.fragments = {}
        self.enabled = {}
        self.active_manual = None
        renderer = family = selected = None
        for path, data in self.original.items():
            net = parse_yaml(data).get("network", {})
            wifis = net.get("wifis", {})
            for kind in ("wifis", "ethernets"):
                for key, entry in net.get(kind, {}).items():
                    if key != "renderer":
                        require((kind == "wifis" or key != name) and
                                not matches_adapter(root, name, entry), "owner")
            renderer = net.get("renderer", renderer)
            family = wifis.get("renderer", family)
            if path.name == self.session.name:
                require(path == self.session and set(wifis) == {name}
                        and set(net) == {"version", "wifis"}, "owner")
            if name not in wifis:
                continue
            section = wifis[name]
            aps = section.get("access-points", {})
            if path == self.session:
                require(len(aps) == 1)
                self.active_manual = next(iter(aps))
                continue
            # Vendor, transient and externally matched devices retain their owner.
            require(path.parent == self.directory and "match" not in section and
                    not path.is_symlink(), "owner")
            selected = section.get("renderer", selected)
            self.fragments[path.name] = section
            self.enabled.update(aps)
        if self.manual.exists():
            require(not self.manual.is_symlink())
            self.original[self.manual] = self.manual.read_bytes()
            stored = json.loads(self.original[self.manual])
            require(set(stored) == {"profiles", "dormant"}, "owner")
        else:
            stored = {"profiles": {}, "dormant": {}}
        self.disabled = stored["profiles"]
        # Only dormant interface sections live in the sidecar. Active Netplan wins.
        if not self.fragments:
            self.fragments = stored["dormant"]
            require(all(Path(p).name == p and p.endswith(".yaml") for p in self.fragments))
            for section in self.fragments.values():
                selected = section.get("renderer", selected)
        require((selected or family or renderer or "networkd") == "networkd", "owner")
        require(not self.enabled.keys() & self.disabled.keys(), "conflict")
        require(self.active_manual is None or self.active_manual in self.disabled)

    def saved(self, current):
        return [dict(id=profile_id(ssid), ssid=ssid, autoConnect=ssid in self.enabled,
                     active=ssid == current) for ssid in [*self.enabled, *self.disabled]]

    def find(self, identifier):
        for ssid in [*self.enabled, *self.disabled]:
            if profile_id(ssid) == identifier:
                return ssid
        raise Failure("conflict")

    def select(self, ssid):
        self.active_manual = ssid if ssid in self.disabled else None

    def forget(self, ssid):
        if self.active_manual == ssid:
            self.active_manual = None
        self.disabled.pop(ssid, None)
        self.enabled.pop(ssid, None)
        for section in self.fragments.values():
            section.get("access-points", {}).pop(ssid, None)

    def enable(self, ssid, config):
        # Existing manual profiles stay on this host until explicitly enabled or forgotten.
        self.disabled.pop(ssid, None)
        if self.active_manual == ssid:
            self.active_manual = None
        if not self.fragments:
            require(self.default not in self.original, "owner")
            self.fragments[self.default.name] = {"renderer": "networkd", "dhcp4": True,
                                                  "optional": True}
        self.enabled[ssid] = config
        first = next(iter(self.fragments.values()))
        first.setdefault("access-points", {})[ssid] = config

    def changes(self):
        result = {}
        # Netplan validates the first fragment before later YAML overrides.
        # Keep one enabled AP there if forgetting its last entry leaves only
        # profiles defined by later files.
        if self.enabled:
            first = next(iter(self.fragments.values())).setdefault("access-points", {})
            if not first:
                ssid = next(iter(self.enabled))
                for fragment in self.fragments.values():
                    fragment.get("access-points", {}).pop(ssid, None)
                first[ssid] = self.enabled[ssid]
        for filename, section in self.fragments.items():
            path = self.directory / filename
            data = self.original.get(path)
            if data is None:
                require(not any(p.name == filename for p in self.original), "owner")
                if self.enabled:
                    result[path] = definition(self.name, section)
                continue
            wifis = parse_yaml(data)["network"]["wifis"]
            previous = deepcopy(wifis)
            if self.enabled:
                wifis[self.name] = section
            else:
                wifis.pop(self.name, None)
            if wifis != previous:
                result[path] = edit_wifis(data, wifis, self.name)

        # networkd requires at least one access point. Keep static addresses etc.
        # in a root-only host file while all networks are manual or forgotten.
        dormant = self.fragments if not self.enabled else {}
        result[self.manual] = encode({"profiles": self.disabled, "dormant": dormant}) \
            if self.disabled or dormant else None
        result[self.session] = None
        if self.active_manual is not None:
            section = {}
            if not self.enabled:
                for fragment in self.fragments.values():
                    merge(section, fragment)
            section["access-points"] = {self.active_manual: self.disabled[self.active_manual]}
            result[self.session] = definition(self.name, section)
        return {p: data for p, data in result.items() if self.original.get(p) != data}
