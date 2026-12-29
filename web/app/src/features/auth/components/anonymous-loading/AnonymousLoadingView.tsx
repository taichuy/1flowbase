import React from 'react';

// The password button uses a filled outline of the spinner below: r=476,
// half-width 36, with round caps. Keep the error cutout even-odd in both hosts.
export const AUTH_LOADING_ICON_PATH =
  'M512 0A512 512 0 0 1 1024 512a36 36 0 0 1-72 0A440 440 0 0 0 512 72a36 36 0 0 1 0-72Z';

export const AUTH_ERROR_ICON_PATH =
  'M512 64a448 448 0 0 1 0 896a448 448 0 0 1 0-896ZM512 466.75 384 338.75 338.75 384 466.75 512 338.75 640 384 685.25 512 557.25 640 685.25 685.25 640 557.25 512 685.25 384 640 338.75Z';

export interface AnonymousLoadingStateProps {
  fullscreen?: boolean;
  compact?: boolean;
  className?: string;
  showSpinner?: boolean;
  showSkeleton?: boolean;
}

// Same geometry as LoadingState's emerald-theme Skeleton/Spin, without its
// runtime providers. The document renderer and anonymous React tree share this.
export function AnonymousLoadingState({
  fullscreen = false,
  compact = false,
  className,
  showSpinner = true,
  showSkeleton = true
}: AnonymousLoadingStateProps) {
  return (
    <div
      className={[
        'loading-state anonymous-loading',
        fullscreen && 'loading-state--fullscreen',
        compact && 'loading-state--compact',
        className
      ]
        .filter(Boolean)
        .join(' ')}
      role="status"
      aria-live="polite"
      aria-label="thinking"
      lang="en"
    >
      <div
        className={`anonymous-loading__spin${showSpinner ? ' anonymous-loading__spin--active' : ''}`}
      >
        {showSpinner && (
          <div className="anonymous-loading__indicator" aria-hidden="true">
            <svg viewBox="0 0 1024 1024" focusable="false" fill="currentColor">
              {/* Round-ended quarter circle in the same 1024-unit viewport. */}
              <path
                d="M512 36a476 476 0 0 1 476 476"
                fill="none"
                stroke="currentColor"
                strokeWidth="72"
                strokeLinecap="round"
              />
            </svg>
            <span>thinking</span>
          </div>
        )}
        <div className="anonymous-loading__container" aria-hidden="true">
          <div className="loading-state__surface">
            {showSkeleton && (
              <div className="anonymous-loading__skeleton">
                <div className="anonymous-loading__section">
                  <div className="anonymous-loading__title" style={{ width: compact ? '38%' : '28%' }} />
                  <ul>
                    {['92%', '84%', '76%', '68%', '52%']
                      .slice(0, compact ? 3 : 5)
                      .map((width) => (
                        <li key={width} style={{ width }} />
                      ))}
                  </ul>
                </div>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
