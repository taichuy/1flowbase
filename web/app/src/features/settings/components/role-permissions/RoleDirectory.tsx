import { Suspense, useMemo, useState, type ReactNode } from 'react';
import { Button, Input, Space, Tag, Typography } from 'antd';
import SearchOutlined from '@ant-design/icons/es/icons/SearchOutlined';
import PlusOutlined from '@ant-design/icons/es/icons/PlusOutlined';
import { i18nText } from '../../../../shared/i18n/text';
import { LoadingState } from '../../../../shared/ui/loading-state/LoadingState';
import { SettingsSectionSurface } from '../SettingsSectionSurface';
import { useRoleDirectory } from './useRoleDirectory';
import type { RolePermissionTab } from './role-permission-tabs';
import './role-permission-panel.css';

export function RoleDirectory({
  tab,
  canManageRoles,
  children
}: {
  tab: RolePermissionTab;
  canManageRoles: boolean;
  children: (directory: ReturnType<typeof useRoleDirectory>) => ReactNode;
}) {
  const directory = useRoleDirectory(tab);
  const {
    rolesQuery,
    selectedRoleCode,
    setSelectedRoleCode,
    setIsCreateModalOpen
  } = directory;
  const [searchQuery, setSearchQuery] = useState('');
  const filteredRoles = useMemo(() => {
    if (!rolesQuery.data) return [];
    const term = searchQuery.toLowerCase();
    return rolesQuery.data.filter(
      (r) =>
        r.name.toLowerCase().includes(term) ||
        r.code.toLowerCase().includes(term)
    );
  }, [rolesQuery.data, searchQuery]);

  return (
    <SettingsSectionSurface heightMode="fill">
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: '24px',
          width: '100%',
          minHeight: 'calc(100vh - 120px)'
        }}
      >
        <div
          className="role-permission-layout"
          data-testid="role-permission-layout"
          style={{
            flex: 1,
            minHeight: 0,
            border: '1px solid #f0f0f0',
            borderRadius: '8px',
            background: '#fff'
          }}
        >
          {/* 左侧：角色列表 */}
          <div
            className="role-permission-layout__rail"
            data-testid="role-permission-rail"
          >
            <div
              style={{
                padding: 16,
                borderBottom: '1px solid #f0f0f0',
                background: '#fff'
              }}
            >
              <Space
                orientation="vertical"
                size="middle"
                style={{ width: '100%' }}
              >
                {canManageRoles && (
                  <Button
                    type="primary"
                    icon={<PlusOutlined />}
                    block
                    onClick={() => setIsCreateModalOpen(true)}
                  >
                    {i18nText('settings', 'auto.create_new_role')}
                  </Button>
                )}
                <Input
                  placeholder={i18nText('settings', 'auto.search_for_roles')}
                  prefix={<SearchOutlined style={{ color: '#bfbfbf' }} />}
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  allowClear
                />
              </Space>
            </div>

            <div style={{ flex: 1, overflowY: 'auto' }}>
              {rolesQuery.isLoading ? (
                <div
                  style={{ padding: 16, textAlign: 'center', color: '#bfbfbf' }}
                >
                  {i18nText('settings', 'auto.loading')}
                </div>
              ) : filteredRoles.length === 0 ? (
                <div
                  style={{ padding: 32, textAlign: 'center', color: '#bfbfbf' }}
                >
                  {i18nText('settings', 'auto.no_role_yet')}
                </div>
              ) : (
                <div style={{ padding: '8px 0' }}>
                  {filteredRoles.map((role) => {
                    const isActive = selectedRoleCode === role.code;
                    return (
                      <button
                        type="button"
                        className="role-permission-layout__role"
                        aria-pressed={isActive}
                        key={role.code}
                        onClick={() => setSelectedRoleCode(role.code)}
                      >
                        <span
                          style={{
                            display: 'flex',
                            justifyContent: 'space-between',
                            alignItems: 'center',
                            marginBottom: 4
                          }}
                        >
                          <Typography.Text
                            strong={isActive}
                            style={{ color: isActive ? '#1677ff' : 'inherit' }}
                          >
                            {role.name}
                          </Typography.Text>
                          {role.is_builtin && (
                            <Tag
                              color="gold"
                              style={{ margin: 0, border: 'none' }}
                            >
                              {i18nText('settings', 'auto.built_in')}
                            </Tag>
                          )}
                        </span>
                        <span
                          style={{
                            display: 'block',
                            fontSize: '12px',
                            color: '#8c8c8c'
                          }}
                        >
                          {role.code}
                        </span>
                      </button>
                    );
                  })}
                </div>
              )}
            </div>
          </div>

          <Suspense fallback={<LoadingState compact />}>
            {children(directory)}
          </Suspense>
        </div>
      </div>
    </SettingsSectionSurface>
  );
}
