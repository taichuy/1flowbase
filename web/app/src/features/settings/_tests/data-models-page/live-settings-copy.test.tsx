import { act, render, screen } from '@testing-library/react';
import { expect, test, vi } from 'vitest';
import { appI18n } from '../../../../shared/i18n/app-i18n';
import { SettingsRouteShell } from '../../pages/settings-page/shell/SettingsRouteShell';
import { DataModelFormDrawer } from '../../components/data-models/DataModelFormDrawer';
import type { PluginFormSchema } from '../../../../shared/schema-ui/v1/contracts/plugin-form-schema';

// Observe the props consumed by the two generic renderers, without remounting
// the settings shell or the drawer (whose schema is memoized by editing mode).
vi.mock('../../../../shared/ui/section-page-layout/SectionPageLayout', () => ({
  SectionPageLayout: ({
    pageTitle,
    pageDescription
  }: {
    pageTitle: string;
    pageDescription: string;
  }) => (
    <>
      <h1>{pageTitle}</h1>
      <p>{pageDescription}</p>
    </>
  )
}));
vi.mock('../../../../shared/schema-ui/v1/form-drawer/SchemaFormDrawer', () => ({
  SchemaFormDrawer: ({ schema }: { schema: PluginFormSchema }) => (
    <>
      {schema.fields.map((field) => (
        <p key={field.key}>{field.description}</p>
      ))}
    </>
  )
}));

test('mounted settings title, description and edit-field help follow en → zh → en', async () => {
  const previous = appI18n.language;
  try {
    await appI18n.changeLanguage('en_US');
    render(
      <>
        <SettingsRouteShell visibleSections={[]} activeSectionKey="">
          {null}
        </SettingsRouteShell>
        <DataModelFormDrawer
          open
          mode="edit"
          model={null}
          source={null}
          compatibleTemplates={[]}
          templatesLoading={false}
          templatesError={null}
          saving={false}
          onClose={vi.fn()}
          onCreate={vi.fn()}
          onUpdate={vi.fn()}
        />
      </>
    );
    for (const locale of ['en_US', 'zh_Hans', 'en_US']) {
      await act(async () => {
        await appI18n.changeLanguage(locale);
      });
      for (const key of [
        'auto.settings',
        'auto.system_management_domain_contains_configurations_related_documents_members_permissions',
        'auto.draft_created_unpublished_state_published_running_api_available',
        'auto.code_stable_identifier_data_model_used_apis_permissions_internal_references',
        'auto.title_name_displayed_management_console_adjusted_according_business_semantics_affecting'
      ]) {
        expect(
          screen.getByText(appI18n.t(key, { ns: 'settings', lng: locale }))
        ).toBeVisible();
      }
    }
  } finally {
    await act(async () => {
      await appI18n.changeLanguage(previous);
    });
  }
});
