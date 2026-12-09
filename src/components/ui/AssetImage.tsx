import { useState, type ReactNode } from "react";

interface AssetImageProps {
  src: string | null;
  alt: string;
  className?: string;
  fallback: ReactNode;
}

export default function AssetImage({ src, alt, className = "", fallback }: AssetImageProps) {
  // The source that failed, not a boolean: a boolean needs an effect to clear it when the source
  // changes, and an error that lands before that effect would be undone when it ran. Comparing
  // sources means a new one is tried and the same one stays failed, whatever the timing.
  const [failedSrc, setFailedSrc] = useState<string | null>(null);

  if (!src || failedSrc === src) {
    return <>{fallback}</>;
  }

  return (
    <img
      src={src}
      alt={alt}
      className={className}
      loading="lazy"
      referrerPolicy="no-referrer"
      onError={() => setFailedSrc(src)}
    />
  );
}
