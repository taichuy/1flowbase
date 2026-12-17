import { repriceConsoleApplicationLogs } from '@1flowbase/api-client';
import { getApplicationsApiBaseUrl } from './applications';

export function repriceApplicationLogs(
  applicationId: string,
  csrfToken: string
) {
  return repriceConsoleApplicationLogs(
    applicationId,
    csrfToken,
    getApplicationsApiBaseUrl()
  );
}
