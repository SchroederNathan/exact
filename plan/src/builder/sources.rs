use super::{Plan, PlanBuilder, PlanError, TypesId};

impl Plan {
    /// Keep the app's source signatures from a validated Plan, including field
    /// defaults and list limits. The result has its own type, field and string ids.
    pub fn app_source_signatures(&self) -> Result<Plan, PlanError> {
        let mut schema = PlanBuilder::new(self.kernel_schema_digest, self.compiler_identity);
        // Number types in first-use order so a view edit cannot renumber a call's types.
        let mut ids = vec![None; self.types.len()];
        let mut order = Vec::new();
        let mut retain = |order: &mut Vec<_>, id: TypesId| {
            *ids[id.0 as usize].get_or_insert_with(|| {
                let next = TypesId(order.len() as u32);
                order.push(id);
                next
            })
        };
        for call in self.app_sources() {
            let params: Vec<_> = call
                .params
                .iter()
                .map(|p| retain(&mut order, self.source_param(p).ty))
                .collect();
            schema.source(self.str(call.name), &params, retain(&mut order, call.ty));
        }
        while let Some(&id) = order.get(schema.plan.types.len()) {
            let mut ty = self.type_(id).clone();
            ty.name = schema.str(self.str(ty.name));
            ty.elem = ty.elem.map(|t| retain(&mut order, t));
            let fields = ty.fields;
            ty.fields.start = schema.plan.fields.len() as u32;
            for from in fields.iter() {
                let mut field = self.field(from).clone();
                field.name = schema.str(self.str(field.name));
                field.ty = retain(&mut order, field.ty);
                #[cfg(exact_field_defaults)]
                if let Some(d) = self.default_for(from) {
                    let new = crate::FieldsId(schema.plan.fields.len() as u32);
                    schema.field_default(new, d.kind, self.str(d.literal));
                }
                schema.plan.fields.push(field);
            }
            schema
                .plan
                .append_type(ty, self.list_maximum(id).map_or(0, |n| n.get()));
        }
        schema.finish()
    }
}
