use super::{ResponseCheck, ResponseMeta};
use insomnia_plugin_api::wasm as abi;
use std::sync::Arc;
use wasmi::{
    Caller, Config, EnforcedLimits, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder,
    TypedFunc,
};

pub const MAX_MODULE_BYTES: usize = 128 * 1024;
const FUEL: u64 = 100_000;
const INVALID: &str = "Invalid WebAssembly check";
const TRAP: &str = "Plugin execution failed";

struct State {
    limits: StoreLimits,
    media: [u8; 255],
    len: usize,
}

struct Program {
    module: Module,
    linker: Linker<State>,
}

#[derive(Clone, Copy, Default)]
pub struct Access {
    pub status: bool,
    pub media_type: bool,
}

/// Compiled code is shared. Permissions are local to the selected check.
#[derive(Clone)]
pub struct WasmCheck(Arc<Program>, Access);

type CheckFn = TypedFunc<(i32, i32), i32>;

impl WasmCheck {
    pub fn with_access(&self, access: Access) -> Self {
        Self(self.0.clone(), access)
    }

    pub fn compile(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_MODULE_BYTES {
            return Err("Plugin exceeds 128 KiB");
        }
        let mut config = Config::default();
        config
            .consume_fuel(true)
            .wasm_multi_memory(false)
            .enforced_limits(EnforcedLimits::strict());
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes).map_err(|_| INVALID)?;
        let mut imports = module.imports();
        if let Some(item) = imports.next()
            && (item.module() != abi::MODULE
                || item.name() != abi::READ_TYPE
                || imports.next().is_some())
        {
            return Err("Unsupported plugin imports");
        }
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap(
                abi::MODULE,
                abi::READ_TYPE,
                |caller: Caller<'_, State>, index: i32| -> i32 {
                    let state = caller.data();
                    state.media[..state.len]
                        .get(index as usize)
                        .copied()
                        .map_or(-1, i32::from)
                },
            )
            .map_err(|_| INVALID)?;
        let plugin = Self(Arc::new(Program { module, linker }), Access::default());
        // Validate the entry point, initial memory and start function before a run can send anything.
        plugin.instance("").map_err(|_| INVALID)?;
        Ok(plugin)
    }

    fn instance(&self, media: &str) -> Result<(Store<State>, CheckFn), &'static str> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(2 * 1024 * 1024)
            .tables(1)
            .table_elements(1024)
            .memories(1)
            .instances(1)
            .trap_on_grow_failure(true)
            .build();
        let mut state = State {
            limits,
            media: [0; 255],
            len: media.len(),
        };
        state
            .media
            .get_mut(..media.len())
            .ok_or(TRAP)?
            .copy_from_slice(media.as_bytes());
        state.media[..media.len()].make_ascii_lowercase();
        let mut store = Store::new(self.0.linker.engine(), state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(FUEL).map_err(|_| TRAP)?;
        let instance = self
            .0
            .linker
            .instantiate_and_start(&mut store, &self.0.module)
            .map_err(|_| TRAP)?;
        let check = instance
            .get_typed_func::<(i32, i32), i32>(&store, abi::ENTRY)
            .map_err(|_| INVALID)?;
        Ok((store, check))
    }
}

impl ResponseCheck for WasmCheck {
    fn failure(&self, response: ResponseMeta<'_>) -> Option<&'static str> {
        let status = if self.1.status { response.status } else { 0 };
        let media = if self.1.media_type {
            response.media_type.unwrap_or_default()
        } else {
            ""
        };
        let Ok((mut store, check)) = self.instance(media) else {
            return Some(TRAP);
        };
        match check.call(&mut store, (status.into(), media.len() as i32)) {
            Ok(abi::PASS) => None,
            Ok(abi::FAIL) => Some("Plugin check failed"),
            _ => Some(TRAP),
        }
    }
}
