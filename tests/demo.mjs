// Disposable history for Windows screenshots. Only seeds a new, empty QA database.
import { DatabaseSync } from "node:sqlite";
import { randomUUID as uuid } from "node:crypto";
import { join } from "node:path";
import { mkdirSync, existsSync } from "node:fs";
import { localDay } from "../src/lib.ts";
const path = join(process.cwd(), "qa-local", "demo", "CarbonClock-QA");
mkdirSync(path, { recursive: true });
const file = join(path, "clock.sqlite");
if (existsSync(file)) throw Error("Use an empty demo directory");
const db = new DatabaseSync(file);
db.exec(`PRAGMA user_version=1;
CREATE TABLE sessions(id TEXT PRIMARY KEY,subject TEXT NOT NULL,start INTEGER NOT NULL,body TEXT NOT NULL,active INTEGER NOT NULL,running INTEGER NOT NULL);
CREATE UNIQUE INDEX single_session ON sessions(active) WHERE active=1;
CREATE UNIQUE INDEX single_running ON sessions(running) WHERE running=1;
CREATE TABLE profile(id INTEGER PRIMARY KEY,body TEXT NOT NULL,rev INTEGER NOT NULL)`);
const subjects = [
  "Спортивное программирование",
  "Английский",
  "Математика",
  "Школа",
].map((name, i) => ({
  id: uuid(),
  name,
  color: "",
  daily: [120, 60, 60, 0][i],
  weekly: [600, 180, 300, 0][i],
  archived: false,
}));
const prefs = {
  lang: "ru",
  theme: "dark",
  selected: subjects[0].id,
  pomo: true,
  show_end: false,
  rules: [
    {
      id: uuid(),
      name: "Урок английского",
      days: [1, 3],
      start: 1080,
      end: 1170,
      enabled: true,
    },
  ],
};
db.prepare("insert into profile values(1,?,0)").run(
  JSON.stringify({ subjects, prefs }),
);
let seed = 19;
const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const insert = db.prepare("insert into sessions values(?,?,?,?,0,0)");
db.exec("begin");
for (let d = 0; d < 365; d++) {
  const today = new Date();
  today.setDate(today.getDate() - d);
  for (let i = 0; i < 4; i++) {
    const minutes =
      d === 0
        ? [75, 42, 10, 0][i]
        : random() < 0.55
          ? 0
          : Math.floor(random() * (i === 0 ? 140 : 75));
    if (!minutes) continue;
    const start = today.setHours(1 + i * 3, 0, 0, 0),
      ms = minutes * 60000,
      end = start + ms;
    const s = {
      id: uuid(),
      subject: subjects[i].id,
      start,
      end,
      recovered: false,
      segments: [
        {
          id: uuid(),
          start,
          end,
          ms,
          date: localDay(today),
          offset: -today.getTimezoneOffset() * 60,
          zone: "Demo",
        },
      ],
    };
    insert.run(s.id, s.subject, start, JSON.stringify(s));
  }
}
db.exec("commit");
db.close();
