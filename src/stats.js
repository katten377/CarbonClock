export const minDay = "0001-01-01", maxDay = "9999-12-31";
// Civil dates are independent of DST and historical local offset transitions.
export const date = (d) => new Date(d + "T12:00:00Z");
export function validDay(d) {
  const x = date(d);
  return typeof d === "string" && /^\d{4}-\d{2}-\d{2}$/.test(d) &&
    d >= minDay && d <= maxDay && Number.isFinite(+x) && x.toISOString().slice(0, 10) === d;
}
function civil(x) {
  if (x.getUTCFullYear() < 1) return minDay;
  if (x.getUTCFullYear() > 9999) return maxDay;
  return x.toISOString().slice(0, 10);
}
export function shift(d, n) {
  const x = date(d);
  x.setUTCDate(x.getUTCDate() + n);
  return civil(x);
}
export const monday = (d) => shift(d, -(date(d).getUTCDay() + 6) % 7);
export function bounds(d, period, start, end) {
  const year = d.slice(0, 4);
  if (period === "range") return start > end ? [end, start] : [start, end];
  if (period === "week") return [monday(d), shift(monday(d), 6)];
  if (period === "year") return [year + "-01-01", year + "-12-31"];
  if (period === "month") {
    const x = date(d);
    x.setUTCMonth(x.getUTCMonth() + 1, 0);
    return [d.slice(0, 8) + "01", civil(x)];
  }
  return [d, d];
}
export function aggregate(sessions, filter, from, to, day) {
  const allowed = filter === null ? null : new Set(filter);
  const days = new Map(),
    rows = new Map(),
    detail = [];
  let total = 0;
  for (const s of sessions) {
    if (allowed && !allowed.has(s.subject)) continue;
    let ms = 0,
      first;
    for (const x of s.segments) {
      days.set(x.date, (days.get(x.date) || 0) + x.ms);
      if (x.date >= from && x.date <= to) {
        rows.set(s.subject, (rows.get(s.subject) || 0) + x.ms);
        total += x.ms;
      }
      if (day === x.date) {
        ms += x.ms;
        first ??= x;
      }
    }
    if (ms > 0)
      detail.push({
        subject: s.subject,
        ms,
        recovered: s.recovered,
        time: (() => {
          const t = new Date(first.start + 1000 * first.offset);
          return [t.getUTCHours(), t.getUTCMinutes()].map(n => String(n).padStart(2, "0")).join(":");
        })(),
      });
  }
  return { rows, days, detail, total };
}
// The completed history doesn't change on timer ticks. Merge its cached result
// with just the current activity rather than scanning every prior session again.
export function combineAggregates(first, second) {
  function merge(a, b) {
    const out = new Map(a);
    for (const [key, value] of b) out.set(key, (out.get(key) || 0) + value);
    return out;
  }
  return {
    rows: merge(first.rows, second.rows),
    days: merge(first.days, second.days),
    detail: [...first.detail, ...second.detail],
    total: first.total + second.total,
  };
}
// Baseline uses all activities so filtering cannot change the meaning of a color.
export function quartiles(totals) {
  const values = totals.filter((x) => x > 0).sort((a, b) => a - b);
  if (!values.length) return [];
  return [1, 2, 3].map((i) => values[Math.ceil((i * values.length) / 4) - 1]);
}
export function intensity(ms, cuts) {
  return ms <= 0 ? 0 : 1 + cuts.filter((c) => ms > c).length;
}
