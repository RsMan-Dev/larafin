//! The types and calls of `wit/extension.wit`: what an extension and the host exchange, and the hooks the host calls.

wasmtime::component::bindgen!({
    path: "../../../wit",
    world: "extension",
    imports: { default: async },
    exports: { default: async },
});
