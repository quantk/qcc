//! The memory screen on the real wasm host, over a `kv` that counts what is read.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use qcc_plugin_host::UiRequest;
use qcc_plugin_host::services::KvStore;
use qcc_plugin_testkit::{Bench, PluginRequest};

/// Counts the listings of keys, which only a load of the whole store makes.
#[derive(Default)]
struct CountingKv {
    values: BTreeMap<String, Vec<u8>>,
    listings: Arc<AtomicUsize>,
}

impl KvStore for CountingKv {
    fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(self.values.get(key).cloned())
    }

    fn put(&mut self, key: &str, value: &[u8]) -> Result<(), String> {
        self.values.insert(key.into(), value.to_vec());
        Ok(())
    }

    fn remove(&mut self, key: &str) -> Result<(), String> {
        self.values.remove(key);
        Ok(())
    }

    fn keys(&mut self, prefix: &str) -> Result<Vec<String>, String> {
        self.listings.fetch_add(1, Ordering::SeqCst);
        Ok(self.values.keys().filter(|key| key.starts_with(prefix)).cloned().collect())
    }
}

#[test]
fn the_screen_loads_the_store_once() {
    let kv = CountingKv::default();
    let listings = kv.listings.clone();
    let bench = Bench::bundled("memory").kv(kv).build();
    let search = |query: &str| {
        let request = UiRequest::Action {
            view: "memory".into(),
            thread: None,
            action: "search".into(),
            value: Some(query.into()),
        };
        bench.call(PluginRequest::Ui(request)).unwrap();
    };

    search("first");
    let loaded = listings.load(Ordering::SeqCst);
    assert!(loaded > 0, "the store was never loaded");
    search("second");
    search("third");
    assert_eq!(listings.load(Ordering::SeqCst), loaded);
}
