// In a Razzia database: tutorial done, stores off. Each start would otherwise trigger a check.
const { DatabaseSync } = require("node:sqlite");
const value = JSON.stringify({
  autostart: true, check_interval_minutes: 360, notify_acquired: true, notify_action: true,
  modes: { epic: "off", gog: "off", steam: "off" }, onboarding_done: true,
});
new DatabaseSync(process.argv[2]).prepare("INSERT OR REPLACE INTO setting (key, value) VALUES ('settings', ?)").run(value);
