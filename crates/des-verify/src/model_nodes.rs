use std::collections::{BTreeMap, BTreeSet};

use des_ir::{BlockKind, BlockSpec, ModelIR, SystemDomain};

pub(crate) struct ModelNode<'a> {
    pub(crate) block: &'a BlockSpec,
    pub(crate) domain: Option<SystemDomain>,
    pub(crate) parent: String,
}

pub(crate) fn model_nodes(model: &ModelIR) -> BTreeMap<String, ModelNode<'_>> {
    let mut nodes = BTreeMap::new();
    collect_nodes(
        model,
        &model.blocks,
        "",
        None,
        &mut BTreeSet::new(),
        &mut nodes,
    );
    nodes
}

fn collect_nodes<'a>(
    model: &'a ModelIR,
    blocks: &'a [BlockSpec],
    parent: &str,
    inherited: Option<SystemDomain>,
    stack: &mut BTreeSet<&'a str>,
    nodes: &mut BTreeMap<String, ModelNode<'a>>,
) {
    for block in blocks {
        let path = if parent.is_empty() {
            block.id.clone()
        } else {
            format!("{parent}/{}", block.id)
        };
        let blueprint = match &block.kind {
            BlockKind::Composite { blueprint } => model.blueprints.get_key_value(blueprint),
            _ => None,
        };
        let domain = block
            .domain
            .or(blueprint.and_then(|(_, spec)| spec.domain))
            .or(inherited);
        nodes.insert(
            path.clone(),
            ModelNode {
                block,
                domain,
                parent: parent.to_owned(),
            },
        );
        if let Some((name, spec)) = blueprint {
            if stack.insert(name.as_str()) {
                collect_nodes(model, &spec.blocks, &path, domain, stack, nodes);
                stack.remove(name.as_str());
            }
        }
    }
}
