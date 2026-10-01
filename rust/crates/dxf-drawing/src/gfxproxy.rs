//! Port of `ezdxf.addons.drawing.gfxproxy.DXFGraphicProxy` over a minimal
//! wrapped-entity model (type name, optional layer, virtual entities).

pub const DEFAULT_LAYER: &str = "0";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VirtualSupport {
    None,
    Method,
    Protocol,
}

#[derive(Debug, Clone)]
pub struct WrappedEntity {
    pub dxftype: String,
    pub layer: Option<String>,
    pub support: VirtualSupport,
    pub virtual_entities: Vec<i64>,
}

#[derive(Debug)]
pub struct DxfGraphicProxy {
    pub entity: WrappedEntity,
    pub layer: String,
}

impl DxfGraphicProxy {
    pub fn new(entity: WrappedEntity) -> Self {
        // the namespace is a copy, so the wrapped entity stays untouched
        let layer = entity.layer.clone().unwrap_or_else(|| DEFAULT_LAYER.to_string());
        DxfGraphicProxy { entity, layer }
    }

    pub fn dxftype(&self) -> &str {
        &self.entity.dxftype
    }

    pub fn set_layer(&mut self, layer: &str) {
        self.layer = layer.to_string();
    }

    /// `copy()` always raises.
    pub fn copy(&self) -> Result<DxfGraphicProxy, &'static str> {
        Err("CopyNotSupported")
    }

    pub fn virtual_entities(&self) -> Vec<i64> {
        match self.entity.support {
            VirtualSupport::None => Vec::new(),
            _ => self.entity.virtual_entities.clone(),
        }
    }
}
