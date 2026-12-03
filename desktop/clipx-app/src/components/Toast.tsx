import { ToastState, dismissToast } from "./toast";

export function Toast({ toasts }: { toasts: ToastState[] }) {
  if (toasts.length === 0) return null;

  return (
    <div className="toast-stack" aria-live="polite">
      {toasts.map(({ id, message, options }) => {
        const {
          onOk,
          onCancel,
          okLabel = "Ok",
          cancelLabel = "Cancel",
          variant = "info",
        } = options;

        return (
          <div key={id} className={`toast-container ${variant}`}>
            <div className="content">
              <div className="toast-message">{message}</div>
              {onCancel && (
                <button
                  className="toast-cancel"
                  onClick={() => {
                    onCancel();
                    dismissToast(id);
                  }}
                >
                  {cancelLabel}
                </button>
              )}
              {onOk && (
                <button
                  className="toast-ok"
                  onClick={() => {
                    onOk();
                    dismissToast(id);
                  }}
                >
                  {okLabel}
                </button>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
