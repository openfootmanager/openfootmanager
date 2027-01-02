import { AlertCircle } from "lucide-react";

export function ManagerFieldError({ id, message }: { id: string; message?: string | null }) {
  if (!message) return null;

  return (
    <p id={id} className="mt-1 flex items-center gap-1 text-caption text-danger">
      <AlertCircle aria-hidden="true" className="h-3 w-3 shrink-0" />
      {message}
    </p>
  );
}
