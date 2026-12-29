import test from "node:test";
import assert from "node:assert/strict";
import {
  intensity,
  quartiles,
  aggregate,
  combineAggregates,
  bounds,
  monday, shift, validDay, date,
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
import { until, countLabel } from "../src/lib.ts";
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

test("cached completed history plus current matches full statistics and never mutates cache", () => {
  const first="2026-12-28", second="2026-12-29";
  const history=[
    {subject:"a",recovered:false,segments:[{date:first,ms:100,start:0,offset:0},{date:second,ms:200,start:1000,offset:0}]},
    {subject:"b",recovered:true,segments:[{date:second,ms:333,start:2000,offset:0}]},
  ];
  const current={subject:"a",recovered:false,segments:[{date:second,ms:123,start:3000,offset:0}]};
  for(const filter of [null,[],["a"],["b"],["a","b"]]) for(const day of ["",first,second]) {
    const cached=aggregate(history,filter,first,second,day);
    const before=aggregate(history,filter,first,second,day);
    const actual=combineAggregates(aggregate([current],filter,first,second,day),cached);
    assert.deepEqual(actual,aggregate([current,...history],filter,first,second,day));
    assert.deepEqual(cached,before);
  }
});

test("local backup confirmation uses correct Russian and English plurals", () => {
  const ru=["сессия","сессии","сессий"], en=["session","sessions"];
  for(const [n,word] of [[0,"сессий"],[1,"сессия"],[2,"сессии"],[4,"сессии"],[5,"сессий"],[11,"сессий"],[14,"сессий"],[21,"сессия"],[22,"сессии"],[105,"сессий"],[112,"сессий"]]) {
    assert.equal(countLabel(n,true,ru,en),n+" "+word);
  }
  assert.equal(countLabel(1,false,ru,en),"1 session");
  assert.equal(countLabel(0,false,ru,en),"0 sessions");
  assert.equal(countLabel(2,false,ru,en),"2 sessions");
});

test("four-digit dates, boundary days and strict validation", () => {
  assert.equal(shift("0001-01-01", 1), "0001-01-02");
  assert.equal(shift("0001-01-01", -1), "0001-01-01");
  assert.equal(shift("9999-12-31", 1), "9999-12-31");
  assert.equal(monday("0001-01-02"), "0001-01-01");
  assert.deepEqual(bounds("0001-01-02","week"),["0001-01-01","0001-01-07"]);
  for (const bad of ["0000-01-01","2026-02-31","10000-01-01","1-01-01"]) assert.equal(validDay(bad),false);
  assert.equal(validDay("0001-01-01"),true);
  assert.doesNotThrow(()=>new Intl.DateTimeFormat("en",{timeZone:"UTC"}).format(date("0001-01-01")));
});
