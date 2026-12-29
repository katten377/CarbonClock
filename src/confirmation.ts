import { readonly, writable } from "svelte/store";

export type Confirmation = {
  title: string;
  message: string;
  accept: string;
  cancel: string;
};

const state = writable<(Confirmation & { id: number }) | null>(null);
export const confirmation = readonly(state);
let nextId = 0;
let pending: { id: number; resolve: (accepted: boolean) => void } | null = null;

// Reject overlapping destructive requests instead of queuing stale intentions.
export function askConfirmation(request: Confirmation): Promise<boolean> {
  if (pending) return Promise.resolve(false);
  return new Promise((resolve) => {
    const id = ++nextId;
    pending = { id, resolve };
    state.set({ ...request, id });
  });
}

export function settleConfirmation(id: number, accepted: boolean) {
  if (!pending || pending.id !== id) return;
  const { resolve } = pending;
  pending = null;
  state.set(null);
  resolve(accepted);
}

export function cancelConfirmation() {
  if (pending) settleConfirmation(pending.id, false);
}
