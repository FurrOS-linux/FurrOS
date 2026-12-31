// Run the exact commands shown to students in both variants of the practice shell.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const read = file => fs.readFileSync(path.join(__dirname, "..", file), "utf8");
const web = file => read("src/academy/web/" + file);
const languages = ["ru", "en", "pl", "es", "de"];
const fixtures = process.argv.includes("--course-json") ? [] : null;
for (const apt of [false, true]) {
  const ctx = vm.createContext({ window: {} });
  for (const lang of languages) vm.runInContext(web("content/" + lang + ".js"), ctx);
  for (const lang of languages) {
    vm.runInContext(web("content/" + lang + ".levels.js") + (apt ? read("ubuntu/academy-apt.js") : ""), ctx);
  }
  vm.runInContext(web("terminal.js"), ctx);
  vm.runInContext(web("keys.js"), ctx);
  assert(ctx.window.FURROS_KEYS.cosmic.keys.some(([key, action]) =>
    key === "Super + Ctrl + V" && action === "clipboardHistory"));
  for (const lang of languages) {
    const course = ctx.window.CONTENT[lang];
    assert.match(course.keydesc.clipboardHistory, /Clippy Land.*CopyQ/);
    if (!apt) {
      assert.match(JSON.stringify(course), /linux-cachyos/);
      assert.doesNotMatch(JSON.stringify(course), /linux-furros/);
    }
    const base = course.chapters.find(ch => ch.id === "hello").quiz[0];
    assert.match(base.a[base.ok], apt ? /Ubuntu/ : /Arch Linux/);
    const chapters = course.chapters.filter(ch => ["packages", "updates"].includes(ch.id));
    assert.equal(chapters.length, 2);
    assert.match(JSON.stringify(chapters), /sudo snapper -c root list/);
    assert.doesNotMatch(JSON.stringify(course), /pre\/post/);
    assert.match(JSON.stringify(chapters), /furros-update/);
    const center = chapters.find(ch => ch.id === "updates").lessons[0].blocks
      .filter(b => b.cmd === "furros-control-center --section updates");
    assert.equal(center.length, 1);
    assert.ok(center[0].note.trim().length > 0, lang + " updates note");
    assert.doesNotMatch(JSON.stringify(chapters), /FurrOS\s+(?:1\.0-beta\.)?4\.\d/i);
    if (!apt) {
      for (const token of ["furros-core", "journalctl --disk-usage", "furros-update --verify-keys", "furros-session-report login", "furros-de xfce", "furros-de --list", "furros-de --plan xfce", "furros-drivers --display-report", "furros-drivers --repair-x11 --check", "findmnt -no FSTYPE /", "nvidia-xorg-abi", "furros-update --plan", "furros-update --history",
                           "furros-update --verify-boot", "recovery-required"]) {
        assert.ok(JSON.stringify(chapters).includes(token), lang + " " + token);
      }
    }
    const rescue = course.chapters.find(ch => ch.id === "rescue");
    const steps = rescue.lessons.flatMap(l => l.blocks);
    const recovery = JSON.stringify(steps);
    for (const token of ["initramfs", "overlay", "systemctl status display-manager"]) {
      assert.ok(recovery.includes(token), lang + " " + token);
    }
    const advanced = id => course.levels.danyok.chapters.find(ch => ch.id === id);
    for (const ch of [rescue, advanced("d-rescue")]) {
      const blocks = ch.lessons.flatMap(l => l.blocks);
      const text = JSON.stringify(ch);
      const tag = [lang, apt ? "Ubuntu" : "Arch", ch.id].join(" ");
      for (const token of ["UUID", "/etc/fstab", "/boot/efi", "ext4", "Btrfs"]) {
        assert.ok(text.includes(token), tag + " " + token);
      }
      assert.equal(blocks.filter(b => b.cmd === "lsblk -f" && b.noRun).length, 1, tag);
      assert.doesNotMatch(text,
        /\/dev\/(?:sd[a-z]|nvme\d+n|mmcblk)|\/mnt\/boot|sudo (?:mount|systemctl restart sddm|mkinitcpio|furrboot-install|rm )|db\.lck/i,
        tag);
    }
    const boot = JSON.stringify(advanced("d-boot"));
    for (const token of ["UEFI x64", "UEFI IA32", "BIOS", "FurrBoot", "GRUB"]) {
      assert.ok(boot.includes(token), lang + " " + token);
    }
    assert.equal(boot.includes("Limine"), !apt);
    assert.match(JSON.stringify(advanced("d-btrfs")), /findmnt -T \/home/);
    assert.match(JSON.stringify(advanced("d-rescue")), /LUKS/);
    const packages = chapters.find(ch => ch.id === "packages").lessons[0].blocks;
    for (const section of ["apps", "desktops"]) {
      const guide = packages.filter(b => b.cmd === "furros-control-center --section " + section);
      assert.equal(guide.length, 1);
      assert.ok(guide[0].note.length > 50);
    }
    if (apt) {
      const all = course.chapters.concat(course.levels.pixie.chapters, course.levels.danyok.chapters);
      assert.equal(all.length, 42);
      assert.match(course.ui.q_update_d, /APT/);
      assert.match(course.ui.q_update_d, /Flatpak/);
      assert.match(course.ui.q_firewall_d, /UFW/);
      // Old chapter identifiers are progress keys, not instructions.
      const visible = JSON.stringify(course, (key, value) => key === "id" ? undefined : value);
      assert.doesNotMatch(visible, /\b(pacman|AUR|snap-pac|yay|linux-lts|mkinitcpio|archlinux|arch-chroot|makepkg|Limine)\b/i);
      for (const chapter of all) {
        assert.ok(chapter.lessons.length > 0 && chapter.quiz.length > 0, chapter.id);
        for (const item of chapter.quiz) {
          assert.ok(item.q && item.a[item.ok], chapter.id);
          assert.equal(new Set(item.a).size, item.a.length, chapter.id + " duplicate answers");
        }
      }
      assert.match(visible, /apt-get -s install/);
      assert.match(visible, /dpkg-deb --contents/);
      assert.match(visible, /sudo dpkg --audit/);
      assert.match(JSON.stringify(packages), /Flathub/);
      assert.match(JSON.stringify(packages), /Xfce.*KDE Plasma.*Niri.*COSMIC/);
      assert.doesNotMatch(JSON.stringify(chapters), /pacman|\bAUR\b|\byay\b|archlinux/i);
      assert.match(JSON.stringify(chapters), /flatpak install/);
    }
    let pending, done;
    const noop = () => {};
    const printed = [];
    const session = ctx.window.FurrTerminal.session("packages", course, text => printed.push(text), noop,
      (_, password, count) => { pending = password; done = count; }, noop);
    if (!apt) {
      session.run("furros-update --plan");
      assert.equal(printed.pop(), course.term.previewOnly);
      session.run("furros-update --history");
      assert.equal(printed.pop(), "—");
    }
    session.run(apt ? "pacman -Ss cowsay" : "apt search cowsay");
    assert.equal(done, 0);
    printed.length = 0;
    if (apt) {
      session.run("apt show gimp");
      assert.match(printed.join("\n"), /Package: gimp/);
      session.run("sudo apt update");
      session.run("practice");
      assert.equal(done, 0);
    }
    course.missions.packages.forEach((line, i) => {
      session.run(line.match(/<code>(.*?)<\/code>/)[1]);
      if (pending) session.run("practice");
      assert.equal(done, i + 1, lang + " " + line);
    });
    assert.equal(done, 5);
    if (apt) {
      assert.match(printed.join("\n"), /Setting up cowsay/);
      assert.match(printed.join("\n"), /Removing cowsay/);
      assert.doesNotMatch(printed.join("\n"), /pacman|AUR|\(1\/1\)|target not found/);
    }
    if (!fixtures) console.log(lang, apt ? "Ubuntu" : "Arch", "OK");
  }
  if (fixtures) fixtures.push({ apt, content: ctx.window.CONTENT, keys: ctx.window.FURROS_KEYS });
}
if (fixtures) process.stdout.write(JSON.stringify(fixtures));
