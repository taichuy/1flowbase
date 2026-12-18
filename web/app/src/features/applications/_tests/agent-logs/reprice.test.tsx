import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { App } from 'antd';
import { expect, test, vi } from 'vitest';
import { appI18n } from '../../../../shared/i18n/app-i18n';
import { AgentLogsRepriceButton } from '../../components/logs/reprice/AgentLogsRepriceButton';
const reprice = vi.hoisted(() => vi.fn());
vi.mock('../../api/log-reprice', () => ({ repriceApplicationLogs: reprice }));
async function confirm() {
  await appI18n.changeLanguage('zh_Hans');
  const refresh = vi.fn();
  render(
    <App>
      <AgentLogsRepriceButton
        applicationId="app"
        csrfToken="session-csrf"
        onFinished={refresh}
      />
    </App>
  );
  fireEvent.click(screen.getByRole('button', { name: '重算费用' }));
  expect(reprice).not.toHaveBeenCalled();
  fireEvent.click(await screen.findByText('确认重算'));
  await waitFor(() =>
    expect(reprice).toHaveBeenCalledWith('app', 'session-csrf')
  );
  await waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
}
test('confirmed application-wide reprice refreshes and reports partial counts', async () => {
  reprice.mockResolvedValueOnce({
    records: 10,
    usage_events: 20,
    changed_events: 7,
    rated_events: 14,
    unmatched_events: 3,
    incomplete_events: 2,
    skipped_events: 1
  });
  await confirm();
  expect(
    await screen.findByText(
      /记录 10.*用量事件 20.*变更 7.*已计价 14.*未匹配 3.*不完整 2.*跳过 1/
    )
  ).toBeInTheDocument();
  expect(screen.getByText(/零价回退/)).toBeInTheDocument();
});
test('failed request warns of possible partial updates and refreshes', async () => {
  reprice.mockReset().mockRejectedValueOnce(new Error('internal'));
  await confirm();
  expect(await screen.findByText(/重算失败.*部分/)).toBeInTheDocument();
});

test('no active session prevents a reprice request', async () => {
  await appI18n.changeLanguage('zh_Hans');
  render(
    <App>
      <AgentLogsRepriceButton
        applicationId="app"
        csrfToken={null}
        onFinished={vi.fn()}
      />
    </App>
  );
  expect(screen.getByRole('button', { name: '重算费用' })).toBeDisabled();
});
