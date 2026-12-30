use super::point_by_id;
use plugin_framework::extension_bus::{compile_extension_graph, compile_managed_interface_module};

#[test]
fn compiled_point_indexes_are_strict_and_match_linear_lookup_including_legacy_create() {
    for interfaces in [
        vec![],
        vec!["model_definitions.update"],
        vec!["z.show", "model_definitions.create", "a.list"],
    ] {
        let module = compile_managed_interface_module(interfaces).unwrap();
        let mut shuffled = module.clone();
        shuffled.extension_points.reverse();
        let graph = compile_extension_graph(vec![shuffled]).unwrap();
        let declared = &module.extension_points;
        let effective = graph.points();
        assert_eq!(declared.len(), effective.len());
        assert!(declared
            .windows(2)
            .all(|pair| pair[0].point_id < pair[1].point_id));
        assert!(effective
            .windows(2)
            .all(|pair| pair[0].descriptor().point_id < pair[1].descriptor().point_id));
        let keys = declared.iter().map(|point| point.point_id.as_str());
        for id in keys.chain(["", "1flowbase.interface.missing.before", "zzz"]) {
            let expected = declared.iter().find(|p| p.point_id.as_str() == id);
            assert_eq!(point_by_id(declared, id, |p| p.point_id.as_str()), expected);
            assert_eq!(
                point_by_id(effective, id, |p| p.descriptor().point_id.as_str())
                    .map(|p| p.descriptor()),
                expected
            );
        }
    }
}
