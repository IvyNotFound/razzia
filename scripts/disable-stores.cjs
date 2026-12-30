// In a Razzia database: tutorial done, stores off. Each start would otherwise trigger a check.
// Updates wait for a click: a newer release on GitHub would otherwise replace the version under test.
const { DatabaseSync } = require("node:sqlite");
const value = JSON.stringify({
  autostart: true, check_interval_minutes: 360, notify_acquired: true, notify_action: true,
  modes: { epic: "off", gog: "off", steam: "off" }, onboarding_done: true, install_updates: false,
});
new DatabaseSync(process.argv[2]).prepare("INSERT OR REPLACE INTO setting (key, value) VALUES ('settings', ?)").run(value);
