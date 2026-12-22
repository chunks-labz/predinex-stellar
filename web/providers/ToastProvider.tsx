"use client";

import React, { createContext, useContext, useState, useCallback } from "react";
import Toast, { ToastType } from "../components/ui/Toast";

interface ToastMessage {
  id: string;
  message: string;
  type?: ToastType;
}

interface ToastContextType {
  showToast: (message: string, type?: ToastType) => string;
  updateToast: (id: string, message: string, type?: ToastType) => void;
  removeToast: (id: string) => void;
}

const ToastContext = createContext<ToastContextType | undefined>(undefined);

export function ToastProvider({ children }: { children: React.ReactNode }) {
  const [toasts, setToasts] = useState<ToastMessage[]>([]);

  const showToast = useCallback((message: string, type: ToastType = "info") => {
    const id = Math.random().toString(36).substring(2, 9);
    setToasts((prev) => [...prev, { id, message, type }]);
    return id;
  }, []);

  const updateToast = useCallback(
    (id: string, message: string, type: ToastType = "info") => {
      setToasts((prev) =>
        prev.map((toast) =>
          toast.id === id ? { ...toast, message, type } : toast,
        ),
      );
    },
    [],
  );

  const removeToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((toast) => toast.id !== id));
  }, []);

  // #1787 — The most recent error message, extracted so it can be injected
  // into a persistent aria-live="assertive" region. A persistent node is
  // important: some screen readers silently ignore content added to a live
  // region that was itself just mounted, so the region must already be in the
  // DOM before any announcement is made.
  const latestErrorMessage = toasts.findLast((t) => t.type === "error")?.message ?? "";

  return (
    <ToastContext.Provider value={{ showToast, updateToast, removeToast }}>
      {children}

      {/*
       * #1787 — Persistent assertive live region for transaction errors.
       * This node is always in the DOM (never conditionally rendered out) so
       * screen readers register it on page load and reliably announce updates.
       * It is visually hidden; the visible Toast components remain the
       * primary UI affordance.
       */}
      <div
        role="alert"
        aria-live="assertive"
        aria-atomic="true"
        className="sr-only"
      >
        {latestErrorMessage}
      </div>

      {/*
       * #458 a11y: aria-live region for screen reader announcements.
       * Individual Toast components also carry role/aria-live for
       * assertive (error) vs polite (others) announcements.
       */}
      <div
        aria-label="Notifications"
        className="fixed bottom-0 right-0 p-4 z-[100] flex flex-col gap-2 pointer-events-none"
      >
        {toasts.map((toast) => (
          <div key={toast.id} className="pointer-events-auto">
            <Toast
              message={toast.message}
              type={toast.type}
              onClose={() => removeToast(toast.id)}
            />
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}

export function useToast() {
  const context = useContext(ToastContext);
  if (!context) {
    throw new Error("useToast must be used within a ToastProvider");
  }
  return context;
}
