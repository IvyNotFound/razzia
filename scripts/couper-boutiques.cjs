// Dans une base de razzia : tutoriel terminé, boutiques coupées. Chaque lancement déclencherait sinon un contrôle.
const { DatabaseSync } = require("node:sqlite");
const value = JSON.stringify({
  autostart: true, check_interval_minutes: 360, notify_acquired: true, notify_action: true,
  modes: { epic: "off", gog: "off", steam: "off" }, onboarding_done: true,
});
new DatabaseSync(process.argv[2]).prepare("INSERT OR REPLACE INTO setting (key, value) VALUES ('settings', ?)").run(value);
