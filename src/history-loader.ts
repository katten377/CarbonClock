export function historyLoader<T>(
  fetch: () => Promise<unknown>,
  apply: (rows: T[]) => void,
  now = () => performance.now(),
) {
  let wanted = -1, loaded = -1, pending = false, retryAt = 0;
  return function refresh(revision: number) {
    if (revision !== wanted) { wanted = revision; retryAt = 0; }
    if (pending || loaded === wanted || now() < retryAt) return;
    pending = true;
    const requested = wanted;
    void fetch().then(rows => {
      if (requested === wanted && Array.isArray(rows)) {
        apply(rows as T[]);
        loaded = requested;
      } else if (requested === wanted) retryAt = now() + 3000;
    }).catch(() => {
      if (requested === wanted) retryAt = now() + 3000;
    }).finally(() => { pending = false; });
  };
}
