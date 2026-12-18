'use client';

import { useId, useRef } from 'react';
import { AlertTriangle, Loader2 } from 'lucide-react';
import { useFocusTrap } from '@/app/lib/hooks/useFocusTrap';
import { useEscapeDismiss } from '@/app/lib/hooks/useEscapeDismiss';

interface ConfirmActionDialogProps {
  isOpen: boolean;
  title: string;
  description: string;
  confirmLabel?: string;
  cancelLabel?: string;
  onConfirm: () => void;
  onCancel: () => void;
  isConfirming?: boolean;
  tone?: 'primary' | 'danger';
}

export function ConfirmActionDialog({
  isOpen,
  title,
  description,
  confirmLabel = 'Confirm',
  cancelLabel = 'Cancel',
  onConfirm,
  onCancel,
  isConfirming = false,
  tone = 'primary',
}: ConfirmActionDialogProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const descriptionId = useId();
  useFocusTrap({ active: isOpen, containerRef });
  useEscapeDismiss({ active: isOpen && !isConfirming, onDismiss: onCancel });

  if (!isOpen) return null;

  const confirmClasses =
    tone === 'danger'
      ? 'bg-red-600 hover:bg-red-500 text-white'
      : 'bg-primary hover:bg-primary/90 text-primary-foreground';

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-sm px-4">
      <div
        ref={containerRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={descriptionId}
        tabIndex={-1}
        className="bg-background border border-border rounded-2xl w-full max-w-md p-6 shadow-2xl outline-none text-left"
      >
        <div className="flex items-center gap-3 mb-4">
          <AlertTriangle className="w-5 h-5 text-amber-500 shrink-0" aria-hidden="true" />
          <h2 id={titleId} className="text-xl font-bold">{title}</h2>
        </div>
        <p id={descriptionId} className="text-sm text-muted-foreground mb-6">{description}</p>
        <p className="text-xs text-amber-500 mb-6">
          This action is irreversible. Check the details before continuing.
        </p>
        <div className="flex gap-3">
          <button
            type="button"
            onClick={onCancel}
            disabled={isConfirming}
            className="flex-1 py-3 rounded-xl border border-border hover:bg-muted font-medium transition-colors disabled:opacity-50 focus:outline-none focus-visible:ring-2 focus-visible:ring-primary focus-visible:ring-offset-2"
          >
            {cancelLabel}
          </button>
          <button
            type="button"
            onClick={onConfirm}
            disabled={isConfirming}
            aria-busy={isConfirming}
            className={`flex-1 py-3 rounded-xl font-bold transition-colors disabled:opacity-50 flex justify-center items-center gap-2 focus:outline-none focus-visible:ring-2 focus-visible:ring-primary focus-visible:ring-offset-2 ${confirmClasses}`}
          >
            {isConfirming && <Loader2 className="w-4 h-4 animate-spin" aria-hidden="true" />}
            {isConfirming ? 'Confirming…' : confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}

export default ConfirmActionDialog;
