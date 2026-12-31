"""Compare both distributions' installation plans without running package commands."""
import argparse
import json
from pathlib import Path
import runpy
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
ARCH = ROOT / "src/drivers/furros_hw.py"
UBUNTU = ROOT / "ubuntu/overlay/usr/lib/furros/drivers/furros_hw.py"
VIRTUAL = ["", "oracle", "kvm", "qemu", "vmware", "microsoft"]
AVAILABLE = [[], ["nvidia-driver-535"], ["nvidia-driver-570", "i965-va-driver"],
             ["nvidia-driver-580-open", "nvidia-driver-580", "linux-cloud-tools-generic"]]
CARDS = [[], ["1234:1111"], ["10de:0df4"], ["10de:1340"], ["10de:1c81"], ["10de:2503"],
         ["1002:68e0"], ["8086:0126"], ["1002:7520", "10de:1c81"], ["8086:0126", "10de:2503"],
         ["10de:2503", "10de:1c81"], ["10de:1c81", "10de:0df4"], ["10de:1c81", "10de:1c82"]]


def cases(ubuntu, cards):
    hw = runpy.run_path(str(UBUNTU if ubuntu else ARCH))
    env = hw["plan"].__globals__
    for i, ids in enumerate(cards):
        for j in range(12 if i < len(CARDS) else 1):
            pci = "\n".join(f"{n:02}:00.0 VGA [0300]: Card{n} [{v}] (rev a1)" for n, v in enumerate(ids))
            if j % 3:
                pci += "\n08:00.0 Network [0280]: Broadcom [14e4:" + ("4365" if j % 3 == 1 else "1313") + "]"
            config = dict(case=f"{int(ubuntu)}-{i}-{j}", pci=pci, ubuntu=ubuntu, multi=bool(j % 2),
                          laptop=bool((i + j) % 3), finger=j == 2, virt=VIRTUAL[(i + j) % len(VIRTUAL)],
                          kernels=list(hw["KERNELS"]) if j % 2 == 0 else [hw["KERNELS"][j % len(hw["KERNELS"])]],
                          available=AVAILABLE[(i + j) % len(AVAILABLE)])
            with patch.dict(env, {"_lspci": lambda: pci, "fingerprint_reader": lambda: config["finger"],
                                  "_apt_has": config["available"].__contains__}):
                plan = hw["plan"](multilib=config["multi"], laptop=config["laptop"], vm=config["virt"])
                config["expected"] = hw["for_kernels"](plan, config["kernels"])
            yield config


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("--devices", type=Path, help="Optional JSON array of additional PCI identifier lists")
    args = parser.parse_args()
    cards = CARDS + (json.loads(args.devices.read_bytes()) if args.devices else [])
    with args.reference.open("x", encoding="utf-8") as out:
        for distro in (False, True):
            for case in cases(distro, cards):
                print(json.dumps(case, ensure_ascii=False), file=out)
