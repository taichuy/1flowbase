import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import {
  App,
  Alert,
  Button,
  Divider,
  Flex,
  Input,
  Select,
  Space,
  Spin,
  Typography
} from 'antd';
import ArrowUpOutlined from '@ant-design/icons/es/icons/ArrowUpOutlined';
import ArrowDownOutlined from '@ant-design/icons/es/icons/ArrowDownOutlined';
import DeleteOutlined from '@ant-design/icons/es/icons/DeleteOutlined';
import HolderOutlined from '@ant-design/icons/es/icons/HolderOutlined';
import { useTranslation } from 'react-i18next';
import { useAuthStore } from '../../../../state/auth-store';
import { useMobilePages } from '../../../frontstage/api/use-mobile-pages';
import {
  saveMobileNavigation,
  type MobileNavigation
} from '../../../frontstage/api/mobile-navigation';
import { pageTreeIconNames } from '../../../frontstage/lib/page-tree-icons/metadata';
import { PageTreeIconPreview } from '../../../frontstage/lib/page-tree-icons/preview';
const icons = pageTreeIconNames.map((value) => ({
  value,
  label: (
    <Space>
      <PageTreeIconPreview
        name={value}
        style={{ width: 16, height: 16, fill: 'currentColor' }}
      />
      {value.replace(/Outlined$/, '')}
    </Space>
  )
}));
export default function MobileSettings({ editable }: { editable: boolean }) {
  const data = useMobilePages();
  const { query, tree, scope } = data;
  const { t } = useTranslation('settings');
  if (query.isError || tree.isError)
    return (
      <Alert
        type="error"
        title={t('system_settings.load_failed')}
        action={
          <Button
            onClick={() => {
              void query.refetch();
              void tree.refetch();
            }}
          >
            {t('system_settings.retry')}
          </Button>
        }
      />
    );
  if (!query.data || !tree.data) return <Spin />;
  return (
    <Editor key={scope} data={data} saved={query.data} editable={editable} />
  );
}
function Editor({
  data,
  saved,
  editable
}: {
  data: ReturnType<typeof useMobilePages>;
  saved: MobileNavigation;
  editable: boolean;
}) {
  const { pages, title, queryKey } = data;
  const { t } = useTranslation('settings');
  const { message } = App.useApp();
  const client = useQueryClient();
  const csrf = useAuthStore((s) => s.csrfToken);
  const [draft, setDraft] = useState<MobileNavigation>();
  const value = draft ?? saved;
  const save = useMutation({
    mutationFn: (next: MobileNavigation) =>
      saveMobileNavigation(next, csrf ?? ''),
    onSuccess: (next) => {
      client.setQueryData(queryKey, next);
      setDraft(undefined);
      void message.success(t('mobile_settings.saved'));
    }
  });
  const disabled = !editable || save.isPending;
  const options = [...pages.values()].map(({ node, parents }) => ({
    value: node.id,
    label: [...parents, node.title].map((text) => title(text)).join(' / ')
  }));
  const items = value.shortcuts;
  const selected = new Set(items.map((item) => item.page_id));
  const available = options.filter((o) => !selected.has(o.value));
  function update(shortcuts: MobileNavigation['shortcuts']) {
    setDraft({ ...value, shortcuts });
  }
  function move(from: number, to: number) {
    if (from < 0 || from === to) return;
    const next = items.slice();
    next.splice(to, 0, ...next.splice(from, 1));
    update(next);
  }
  function iconPicker(
    icon: string | null,
    change: (name: string | null) => void,
    home = false
  ) {
    return (
      <Select
        className="mobile-settings-icon"
        disabled={disabled}
        aria-label={
          home ? t('mobile_settings.home_icon') : t('mobile_settings.icon')
        }
        allowClear
        showSearch
        placeholder={
          home
            ? t('mobile_settings.default_icon')
            : t('mobile_settings.inherit')
        }
        options={icons}
        value={icon}
        onChange={(name) => change(name ?? null)}
      />
    );
  }
  return (
    <Flex vertical gap="middle">
      <Typography.Text type="secondary">
        {t('mobile_settings.description')}
      </Typography.Text>
      <Typography.Title level={4}>{t('mobile_settings.home')}</Typography.Title>
      <Flex wrap gap="middle">
        <Flex className="mobile-settings-home" vertical gap={6}>
          <Typography.Text>{t('mobile_settings.page')}</Typography.Text>
          <Select
            className="mobile-settings-page"
            disabled={disabled}
            aria-label={t('mobile_settings.page')}
            showSearch={{ optionFilterProp: 'label' }}
            allowClear
            options={options}
            placeholder={t('mobile_settings.default')}
            value={value.home_page_id}
            onChange={(id) => setDraft({ ...value, home_page_id: id ?? null })}
          />
        </Flex>
        <Flex vertical gap={6}>
          <Typography.Text>{t('mobile_settings.home_icon')}</Typography.Text>
          {iconPicker(
            value.home_icon,
            (home_icon) => setDraft({ ...value, home_icon }),
            true
          )}
        </Flex>
      </Flex>
      <Divider />
      <Typography.Title level={4}>
        {t('mobile_settings.shortcuts')}
      </Typography.Title>
      <Typography.Text type="secondary">
        {t('mobile_settings.help')}
      </Typography.Text>
      {items.map((item, index) => {
        function patch(fields: Partial<typeof item>) {
          update(items.map((i) => (i === item ? { ...item, ...fields } : i)));
        }
        return (
          <Flex
            key={item.page_id}
            gap="small"
            align="center"
            wrap
            onDragOver={(e) => {
              if (!disabled) e.preventDefault();
            }}
            onDrop={(e) => {
              if (!disabled)
                move(
                  items.findIndex(
                    (i) =>
                      i.page_id ===
                      e.dataTransfer.getData('application/x-page-id')
                  ),
                  index
                );
            }}
          >
            <span
              draggable={!disabled}
              onDragStart={(e) =>
                e.dataTransfer.setData('application/x-page-id', item.page_id)
              }
            >
              <HolderOutlined />
            </span>
            <Select
              className="mobile-settings-page"
              disabled={disabled}
              aria-label={t('mobile_settings.target')}
              showSearch={{ optionFilterProp: 'label' }}
              options={options.filter(
                (o) => o.value === item.page_id || !selected.has(o.value)
              )}
              value={item.page_id}
              onChange={(page_id) => patch({ page_id })}
            />
            <Input
              className="mobile-settings-label"
              disabled={disabled}
              aria-label={t('mobile_settings.label')}
              placeholder={title(pages.get(item.page_id)?.node.title)}
              value={item.label ?? ''}
              onChange={(e) => patch({ label: e.target.value || null })}
            />
            {iconPicker(item.icon, (icon) => patch({ icon }))}
            <Space size={0}>
              <Button
                type="text"
                disabled={disabled || index === 0}
                aria-label={t('mobile_settings.up')}
                icon={<ArrowUpOutlined />}
                onClick={() => move(index, index - 1)}
              />
              <Button
                type="text"
                disabled={disabled || index === items.length - 1}
                aria-label={t('mobile_settings.down')}
                icon={<ArrowDownOutlined />}
                onClick={() => move(index, index + 1)}
              />
              <Button
                type="text"
                danger
                disabled={disabled}
                aria-label={t('mobile_settings.remove')}
                icon={<DeleteOutlined />}
                onClick={() => update(items.filter((i) => i !== item))}
              />
            </Space>
          </Flex>
        );
      })}
      <Select
        className="mobile-settings-page"
        showSearch={{ optionFilterProp: 'label' }}
        disabled={disabled || !available.length}
        aria-label={t('mobile_settings.add')}
        placeholder={t('mobile_settings.add')}
        options={available}
        value={null}
        onChange={(page_id: string) =>
          update([...items, { page_id, label: null, icon: null }])
        }
      />
      {save.isError && (
        <Alert type="error" title={t('system_settings.save_failed')} />
      )}
      <Space>
        <Button
          type="primary"
          disabled={disabled || !draft}
          loading={save.isPending}
          onClick={() =>
            save.mutate({
              ...value,
              shortcuts: items.map((i) => ({
                ...i,
                label: i.label?.trim() || null
              }))
            })
          }
        >
          {t('auto.save')}
        </Button>
        <Button
          disabled={disabled}
          onClick={() => {
            setDraft(undefined);
            save.reset();
          }}
        >
          {t('auto.reset')}
        </Button>
      </Space>
    </Flex>
  );
}
