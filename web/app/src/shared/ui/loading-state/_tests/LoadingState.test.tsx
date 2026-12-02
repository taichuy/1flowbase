import { AppThemeProvider } from '@1flowbase/ui/app-theme-provider';
import Spin from 'antd/es/spin';
import { render, screen } from '@testing-library/react';
import { afterEach, describe, expect, test } from 'vitest';

import { appI18n } from '../../../i18n/app-i18n';
import { LoadingState } from '../LoadingState';

describe('LoadingState', () => {
  afterEach(async () => {
    await appI18n.changeLanguage('en_US');
  });

  test('uses the fixed English loading label in every locale', async () => {
    await appI18n.changeLanguage('zh_Hans');
    render(<LoadingState />);

    expect(
      screen.getByRole('status', { name: 'thinking' })
    ).toBeInTheDocument();
    expect(screen.getByText('thinking')).toBeInTheDocument();
  });

  test('keeps the named polite status on a flow container for the rendered skeleton', () => {
    render(<LoadingState />);

    const status = screen.getByRole('status', { name: 'thinking' });
    expect(status.tagName).toBe('DIV');
    expect(status).toHaveAttribute('aria-live', 'polite');
    const surface = status.querySelector('div.loading-state__surface');
    expect(surface).toHaveAttribute('aria-hidden', 'true');
    expect(surface?.querySelector('.ant-skeleton')).toBeInstanceOf(HTMLDivElement);
  });

  test('uses the large circular loading indicator', () => {
    render(<LoadingState />);

    expect(document.querySelector('.anticon-loading')).toHaveStyle({
      color: 'var(--color-accent, #1677ff)',
      fontSize: '48px'
    });
    expect(document.querySelector('.ant-spin-description')).toHaveStyle({
      color: 'var(--color-accent, #1677ff)'
    });
  });

  test('uses the shared indicator and caption on a default Spin with a local description', () => {
    render(
      <AppThemeProvider>
        <Spin size="small" description="正在更新">
          <div>Report</div>
        </Spin>
      </AppThemeProvider>
    );

    const status = screen.getByRole('status', { name: 'thinking' });
    expect(status.querySelector('.anticon-loading')).toHaveStyle({ fontSize: '48px' });
    expect(screen.getByText('thinking')).toBeVisible();
    expect(screen.getByText('正在更新')).not.toBeVisible();
  });

  test('supports fullscreen and compact layout variants', () => {
    render(<LoadingState fullscreen compact />);

    expect(screen.getByRole('status', { name: 'thinking' })).toHaveClass(
      'loading-state',
      'loading-state--fullscreen',
      'loading-state--compact'
    );
  });
});
