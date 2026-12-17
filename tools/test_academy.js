// Run the exact commands shown to students in both variants of the practice shell.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const read = file => fs.readFileSync(path.join(__dirname, "..", file), "utf8");
const web = file => read("src/academy/web/" + file);
const languages = ["ru", "en", "pl", "es"];
for (const apt of [false, true]) {
  const ctx = vm.createContext({ window: {} });
  for (const lang of languages) vm.runInContext(web("content/" + lang + ".js"), ctx);
  for (const lang of languages) {
    vm.runInContext(web("content/" + lang + ".levels.js") + (apt ? read("ubuntu/academy-apt.js") : ""), ctx);
  }
  vm.runInContext(web("terminal.js"), ctx);
  for (const lang of languages) {
    const course = ctx.window.CONTENT[lang];
    const base = course.chapters.find(ch => ch.id === "hello").quiz[0];
    assert.match(base.a[base.ok], apt ? /Ubuntu/ : /Arch Linux/);
    const chapters = course.chapters.filter(ch => ["packages", "updates"].includes(ch.id));
    assert.equal(chapters.length, 2);
    assert.match(JSON.stringify(chapters), /sudo snapper -c root list/);
    assert.doesNotMatch(JSON.stringify(course), /pre\/post/);
    assert.match(JSON.stringify(chapters), /furros-update/);
    if (apt) {
      assert.doesNotMatch(JSON.stringify(chapters), /pacman|\bAUR\b|\byay\b|archlinux/i);
      assert.match(JSON.stringify(chapters), /flatpak install/);
    }
    let pending, done;
    const noop = () => {};
    const session = ctx.window.FurrTerminal.session("packages", course, noop, noop,
      (_, password, count) => { pending = password; done = count; }, noop);
    if (apt) {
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
    console.log(lang, apt ? "Ubuntu" : "Arch", "OK");
  }
}
