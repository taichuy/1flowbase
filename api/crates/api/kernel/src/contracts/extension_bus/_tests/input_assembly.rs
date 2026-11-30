use super::*;

#[test]
fn managed_service_point_admits_declared_plugin_data_read_without_broadening_resource_point() {
    let points = managed_host_extension_points().expect("host points");
    let managed = points
        .iter()
        .find(|point| point.point_id.as_str() == plugin_framework::MANAGED_SERVICE_POINT)
        .expect("managed service point");
    for permission in ["plugin_data.owned.read", "plugin_data.owned.write"] {
        assert!(
            managed
                .allowed_permissions
                .contains(&PermissionCode::new(permission).unwrap()),
            "{permission} must pass graph admission before scoped runtime authorization"
        );
    }
    assert!(!managed
        .allowed_permissions
        .contains(&PermissionCode::new("plugin_data.global.read").unwrap()));
    let resource = points
        .iter()
        .find(|point| point.point_id.as_str() == "1flowbase.plugin-data.owned-collection")
        .expect("owned resource point");
    assert_eq!(
        resource.allowed_permissions,
        [PermissionCode::new("plugin_data.owned.write").unwrap()]
            .into_iter()
            .collect()
    );
}
