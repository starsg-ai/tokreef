"""Validate release metadata and bundled license inventories with Python 3.11+."""
import json
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parent.parent


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def check_inventory(name, packages):
    text = read(f"licenses/{name}.txt")
    actual = set(re.findall(r"^(\S+) (\d[^ ]*) \| ", text, re.MULTILINE))
    require(actual == packages, f"{name} inventory mismatch: {sorted(actual ^ packages)}")
    require(f"— {len(packages)} locked components" in read("THIRD_PARTY_NOTICES.md"),
            f"Update the {name} count in THIRD_PARTY_NOTICES.md")


manifest = tomllib.loads(read("Cargo.toml"))["package"]
require(manifest["name"] == "tokreef", "Expected tokreef in Cargo.toml")
version = manifest["version"]
require(re.fullmatch(r"\d+\.\d+\.\d+", version), "Expected a numeric release version")
lock = tomllib.loads(read("Cargo.lock"))["package"]
local = [p for p in lock if p["name"] == manifest["name"] and "source" not in p]
require(len(local) == 1 and local[0]["version"] == version, "Stale Cargo.lock")
web = json.loads(read("web/package.json"))
npm = json.loads(read("web/package-lock.json"))
for package in (web, npm, npm["packages"][""]):
    require(package["name"] == "tokreef-web", "Check web package name")
    require(package["version"] == version, "Web and Rust versions differ")
require(manifest["license"] == web["license"] == "Apache-2.0", "Check license metadata")
require('org.opencontainers.image.title="TokReef"' in read("Dockerfile"), "Check image title")
for path, marker in {
    "Dockerfile": f'org.opencontainers.image.version="{version}"',
    "deploy/tokreef.service": "ExecStart=/opt/tokreef/tokreef ",
    "scripts/run-native.sh": "$root/target/release/tokreef",
    "web/index.html": "<title>TokReef</title>",
    "docker-compose.yml": f"image: tokreef-local:{version}",
    "deploy/kubernetes.yaml": f"image: registry.example.com/starsg/tokreef:{version}",
    "CHANGELOG.md": f"## {version} ",
    "README.md": f"tokreef-local:{version} ",
    "README.zh-CN.md": f"tokreef-local:{version} ",
}.items():
    require(marker in read(path), f"{path} does not match {version}")
check_inventory("Rust", {(p["name"], p["version"]) for p in lock if "source" in p})
check_inventory("Web", {(p.get("name", key.split("node_modules/")[-1]), p["version"])
                        for key, p in npm["packages"].items() if key})
for path in [*ROOT.glob("*.md"), *(ROOT / "docs").glob("*.md")]:
    for target in re.findall(r"\]\(([^)]+)\)", read(path)):
        if not target.startswith(("https:", "http:", "mailto:", "#")):
            require((path.parent / target.split("#")[0]).exists(), f"{path.name}: missing {target}")
print(f"TokReef {version} metadata, package inventories and document links OK")
