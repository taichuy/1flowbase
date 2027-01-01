import { useEffect } from 'react';
import './session-notice.css';
import { useAuthStore } from '../../../state/auth-store';
import { useAuthTranslation } from '../lib/auth-i18n';

// The anonymous entry has no console message provider.
export function SessionNotice() {
  const notice = useAuthStore((state) => state.sessionNotice);
  const { t } = useAuthTranslation();

  useEffect(() => {
    if (!notice) return;
    const dismiss = () => useAuthStore.getState().dismissSessionNotice();
    const controller = new AbortController();
    for (const type of ['pointerdown', 'click', 'keydown', 'wheel', 'scroll']) {
      window.addEventListener(type, dismiss, {
        capture: true,
        passive: true,
        signal: controller.signal
      });
    }
    const timeout = window.setTimeout(dismiss, 3000);
    return () => {
      controller.abort();
      window.clearTimeout(timeout);
    };
  }, [notice]);

  if (!notice) return null;
  return (
    <output className="auth-sign-in-notice">
      <svg
        aria-hidden="true"
        width="16"
        height="16"
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
      >
        <circle cx="8" cy="8" r="6.5" />
        <path d="M8 5v.1M8 8v3" />
      </svg>
      {notice === 'expired' ? t('sign_in.expired') : t('sign_in.signed_out')}
    </output>
  );
}
