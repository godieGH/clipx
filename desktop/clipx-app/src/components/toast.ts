export type ToastVariant = "error" | "info";

export interface ToastOptions {
  variant?: ToastVariant;
  onOk?: () => void;
  onCancel?: () => void;
  okLabel?: string;
  cancelLabel?: string;
  /** ms before auto-dismiss. Defaults to 4000 without actions; with
   *  onOk/onCancel the toast stays until answered unless this is set. */
  duration?: number;
}

export interface ToastState {
  id: number;
  message: string;
  options: ToastOptions;
}

type Listener = (toasts: ToastState[]) => void;

const MAX_TOASTS = 4;

let listener: Listener | null = null;
let counter = 0;
let toasts: ToastState[] = [];
const timers = new Map<number, ReturnType<typeof setTimeout>>();

function emit() {
  listener?.(toasts);
}

function clearTimer(id: number) {
  const t = timers.get(id);
  if (t) {
    clearTimeout(t);
    timers.delete(id);
  }
}

export function showToast(message: string, options: ToastOptions = {}) {
  const toast: ToastState = { id: ++counter, message, options };
  toasts = [...toasts, toast];
  while (toasts.length > MAX_TOASTS) {
    clearTimer(toasts[0].id);
    toasts = toasts.slice(1);
  }
  emit();

  const hasActions = !!(options.onOk || options.onCancel);
  const duration = options.duration ?? (hasActions ? null : 4000);
  if (duration !== null) {
    timers.set(
      toast.id,
      setTimeout(() => dismissToast(toast.id), duration),
    );
  }
  return toast.id;
}

/** Dismiss one toast by id, or every toast when called without an id. */
export function dismissToast(id?: number) {
  if (id === undefined) {
    timers.forEach((t) => clearTimeout(t));
    timers.clear();
    toasts = [];
  } else {
    clearTimer(id);
    toasts = toasts.filter((t) => t.id !== id);
  }
  emit();
}

export function subscribeToast(l: Listener) {
  listener = l;
  l(toasts);
  return () => {
    if (listener === l) listener = null;
  };
}
