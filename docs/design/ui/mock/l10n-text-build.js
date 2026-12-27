// Usage: node docs/design/ui/mock/l10n-text-build.js   (writes l10n-text.js; needs only Node). Run it after changing a text of
// docs/design/ui/text/*.toml. A page opened as a file cannot read the .toml files, so l10n.js reads this copy of the
// translated texts of the screens and the notices. l10n-fit.js stops when the copy is old.
const fs = require("fs");
const path = require("path");
const TEXT = path.resolve(__dirname, "../text");
const FILES = ["common", "main_window", "settings", "dialogs", "setup", "calibration", "notice"];
const LANGS = ["en", "zh-Hans", "zh-Hant", "ko"];

// The .toml files write a string the same way as JSON, in one line.
function build() {
  const all = {};
  for (const file of FILES) {
    let item = null;
    for (const line of fs.readFileSync(path.join(TEXT, `${file}.toml`), "utf8").split(/\r?\n/)) {
      const head = line.match(/^\[([a-z0-9_]+)\]$/);
      if (head) { item = head[1]; continue; }
      const text = line.match(/^([A-Za-z-]+) = (".*")$/);
      if (text && item && LANGS.includes(text[1])) (all[text[1]] = all[text[1]] || {})[`${file}.${item}`] = JSON.parse(text[2]);
    }
  }
  const out = Object.fromEntries(LANGS.filter((l) => all[l]).map((l) => [l, all[l]]));
  return "// Written by l10n-text-build.js from docs/design/ui/text/*.toml. Do not edit.\nwindow.OpenUTCatalog = " +
    JSON.stringify(out, null, 1).replace(/\u00A0/g, "\\u00A0") + ";\n";
}

const OUT = path.join(__dirname, "l10n-text.js");
module.exports = { build, OUT };
if (require.main === module) {
  fs.writeFileSync(OUT, build());
  console.log("wrote", OUT);
}
