import test from "node:test";
import assert from "node:assert/strict";
import {
  intensity,
  quartiles,
  aggregate,
  bounds,
  monday,
} from "../src/stats.js";
test("relative scale works from the first day", () => {
  assert.equal(intensity(0, quartiles([])), 0);
  assert.equal(intensity(5000000, quartiles([5000000])), 1);
  assert.equal(intensity(300, quartiles([1, 2, 3, 300])), 4);
});
test("week and leap year", () => {
  assert.equal(monday("2027-01-03"), "2026-12-28");
  assert.deepEqual(bounds("2024-02-10", "month"), ["2024-02-01", "2024-02-29"]);
});
test("multi-selection and exact milliseconds", () => {
  const date = "2026-12-28",
    sessions = [101, 202, 777].map((ms, i) => ({
      subject: String(i),
      segments: [{ date, ms, start: 0, offset: 0 }],
    }));
  for (const [filter, n] of [
    [null, 1080],
    [[], 0],
    [["0", "1"], 303],
    [["2"], 777],
  ]) {
    const result = aggregate(sessions, filter, date, date, date);
    assert.equal(result.total, n);
    assert.equal(result.days.get(date) || 0, n);
    assert.equal(
      result.detail.reduce((sum, x) => sum + x.ms, 0),
      n,
    );
  }
});
test("relative heatmap ignores zero days and handles ties", () => {
  const cuts = quartiles([0, 10, 20, 20, 30, 40, 50, 60, 900]);
  assert.deepEqual(cuts, [20, 30, 50]);
  assert.deepEqual(
    [0, 1, 20, 21, 31, 51].map((x) => intensity(x, cuts)),
    [0, 1, 1, 2, 3, 4],
  );
  assert.deepEqual(quartiles([0, 1, 2, 3]), [1, 2, 3]);
});
import { until } from "../src/lib.ts";
test("one-off times merge with weekly times across midnight", () => {
  const p = {
    rules: [
      { enabled: true, date: "2026-12-31", days: [], start: 1380, end: 60 },
      { enabled: true, days: [4], start: 45, end: 120 },
    ],
  };
  assert.equal(until(p, new Date("2027-01-01T00:10")), "02:00");
  assert.equal(until(p, new Date("2027-01-08T00:10")), "");
});
