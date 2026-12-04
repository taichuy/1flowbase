type Translate = (key: string) => string;

export function mcpStatusLabel(value: string, t: Translate): string {
  switch (value) {
    case 'draft':
      return t('status.draft');
    case 'enabled':
      return t('status.enabled');
    case 'disabled':
      return t('status.disabled');
    case 'archived':
      return t('status.archived');
    default:
      return value;
  }
}

export function mcpStatusOptions(t: Translate) {
  return ['draft', 'enabled', 'disabled', 'archived'].map((value) => ({
    value,
    label: mcpStatusLabel(value, t)
  }));
}

export function mcpRiskLabel(value: string, t: Translate): string {
  switch (value) {
    case 'low':
      return t('risk.low');
    case 'medium':
      return t('risk.medium');
    case 'high':
      return t('risk.high');
    case 'critical':
      return t('risk.critical');
    default:
      return value;
  }
}

export function mcpRiskOptions(t: Translate) {
  return ['low', 'medium', 'high', 'critical'].map((value) => ({
    value,
    label: mcpRiskLabel(value, t)
  }));
}
