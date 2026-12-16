use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn build_runs_async_body_only_when_polled_and_drops_abandoned_future() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_async_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_async_{nonce}"));
    fs::write(
        &source,
        r#"
async fn announce(message: string) -> i32 {
    print(message)
    return 7
}
async fn relay(message: string) -> i32 {
    return await announce(message)
}
async fn finish() {
    print("finished")
}
async fn finish_after() {
    await finish()
}
fn main() -> i32 {
    let abandoned = relay(String.from("not polled"))
    let pending = relay(String.from("observed"))
    block_on(finish_after())
    return block_on(pending)
}
"#,
    )
    .expect("write async source fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    if !build.status.success() {
        let _ = fs::remove_file(&source);
        let _ = fs::remove_file(&binary);
        panic!(
            "async fixture should build\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        );
    }

    let run = Command::new(&binary).output().expect("run async fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);

    assert_eq!(run.status.code(), Some(7));
    assert_eq!(run.stdout, b"finished \nobserved \n");
}

#[test]
fn fiber_runtime_preserves_stack_across_yield_and_resume() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_fiber_{nonce}.c"));
    let binary = std::env::temp_dir().join(format!("nova_fiber_{nonce}"));
    let harness = r#"
static int stage;

static void fiber_entry(void *argument) {
    (void)argument;
    stage = 1;
    nova_rt_fiber_yield();
    stage = 2;
}

int main(void) {
    void *fiber = nova_rt_fiber_create(fiber_entry, NULL);
    if (stage != 0) return 1;
    nova_rt_fiber_resume(fiber);
    if (stage != 1) return 2;
    nova_rt_fiber_resume(fiber);
    if (stage != 2) return 3;
    nova_rt_fiber_resume(fiber);
    if (stage != 2) return 4;
    nova_rt_fiber_destroy(fiber);
    return 0;
}
"#;
    fs::write(
        &source,
        format!("{}\n{harness}", include_str!("../runtime/async.c")),
    )
    .expect("write fiber runtime harness");

    let compile = Command::new("cc")
        .arg("-pthread")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("compile fiber runtime harness");
    if !compile.status.success() {
        let _ = fs::remove_file(&source);
        let _ = fs::remove_file(&binary);
        panic!(
            "fiber runtime harness should compile\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&compile.stdout),
            String::from_utf8_lossy(&compile.stderr)
        );
    }

    let run = Command::new(&binary)
        .status()
        .expect("run fiber runtime harness");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert!(run.success(), "fiber runtime returned {run}");
}

#[test]
fn spawn_builds_and_joins_multiple_futures() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_spawn_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_spawn_{nonce}"));
    fs::write(
        &source,
        r#"
async fn answer(value: i32) -> i32 {
    return value
}
async fn relay(value: i32) -> i32 {
    return await answer(value)
}
async fn combine() -> i32 {
    let first = spawn(relay(20))
    let second = spawn(relay(22))
    let first_value = await first
    let second_value = await second
    return first_value + second_value
}
fn main() -> i32 {
    return block_on(combine())
}
"#,
    )
    .expect("write spawn source fixture");

    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run nova build");
    if !build.status.success() {
        let _ = fs::remove_file(&source);
        let _ = fs::remove_file(&binary);
        panic!(
            "spawn fixture should build\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        );
    }

    let run = Command::new(&binary).status().expect("run spawn fixture");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert_eq!(run.code(), Some(42));
}

#[test]
fn worker_pool_runs_tasks_in_parallel_and_detaches_dropped_handles() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after UNIX epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_pool_{nonce}.c"));
    let binary = std::env::temp_dir().join(format!("nova_pool_{nonce}"));
    let harness = r#"
#include <stdatomic.h>
#include <stdbool.h>
#include <time.h>

typedef bool (*PollFn)(void *, void *, void *);
typedef void (*DropFn)(void *);
typedef struct { PollFn poll; DropFn drop; } FutureHeader;
typedef struct {
    FutureHeader header;
    int value;
    bool completed;
} TestFuture;

static atomic_int active;
static atomic_int maximum_active;
static atomic_int dropped;

static bool test_poll(void *opaque, void *out, void *exception_out) {
    (void)exception_out;
    TestFuture *future = opaque;
    if (!future->completed) {
        int now = atomic_fetch_add(&active, 1) + 1;
        int maximum = atomic_load(&maximum_active);
        while (maximum < now && !atomic_compare_exchange_weak(&maximum_active, &maximum, now)) {}
        struct timespec delay = { .tv_sec = 0, .tv_nsec = 80000000 };
        nanosleep(&delay, NULL);
        future->completed = true;
        atomic_fetch_sub(&active, 1);
    }
    if (out != NULL) *(int *)out = future->value;
    return true;
}

static void test_drop(void *opaque) {
    atomic_fetch_add(&dropped, 1);
    free(opaque);
}

static TestFuture *new_future(int value) {
    TestFuture *future = calloc(1, sizeof(*future));
    if (future == NULL) return NULL;
    future->header.poll = test_poll;
    future->header.drop = test_drop;
    future->value = value;
    return future;
}

int main(void) {
    FutureHeader *detached = nova_rt_spawn(new_future(7));
    FutureHeader *joined = nova_rt_spawn(new_future(42));
    if (detached == NULL || joined == NULL) return 1;
    detached->drop(detached);
    int result = 0;
    while (!joined->poll(joined, &result, NULL)) {}
    joined->drop(joined);
    nova_rt_shutdown();
    return result == 42 && atomic_load(&maximum_active) >= 2 && atomic_load(&dropped) == 2 ? 0 : 2;
}
"#;
    fs::write(
        &source,
        format!("{}\n{harness}", include_str!("../runtime/async.c")),
    )
    .expect("write worker pool harness");

    let compile = Command::new("cc")
        .arg("-pthread")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("compile worker pool harness");
    if !compile.status.success() {
        let _ = fs::remove_file(&source);
        let _ = fs::remove_file(&binary);
        panic!(
            "worker pool harness should compile\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&compile.stdout),
            String::from_utf8_lossy(&compile.stderr)
        );
    }

    let run = Command::new(&binary)
        .status()
        .expect("run worker pool harness");
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&binary);
    assert!(run.success(), "worker pool harness returned {run}");
}

#[test]
fn future_detruit_chaque_argument_et_resultat_une_seule_fois() {
    // un argument passé au corps démarré, un résultat déjà pris par `poll`
    // et le résultat absent d'un corps qui a levé ne sont pas détruits par
    // la future ; un argument d'une future jamais démarrée l'est
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge postérieure à l'epoch")
        .as_nanos();
    let source = std::env::temp_dir().join(format!("nova_async_drop_{nonce}.nx"));
    let binary = std::env::temp_dir().join(format!("nova_async_drop_{nonce}"));
    fs::write(
        &source,
        r#"
struct Boite {
    n: i64,
}

impl Boite {
    fn drop(&mut self) {
        print("drop", self.n)
    }
}

async fn fabrique(x: i64) -> Boite {
    return Boite { n: x }
}

async fn echoue(b: Boite) -> Boite {
    if b.n > 0 {
        raise 3
    }
    return Boite { n: 0 }
}

async fn garde(b: Boite) -> i64 {
    return b.n
}

fn main() -> i32 {
    let b = block_on(fabrique(7))
    print("lu", b.n)
    print("garde", block_on(garde(Boite { n: 5 })))
    let f = fabrique(8)
    let g = echoue(Boite { n: 9 })
    try {
        let h = block_on(echoue(Boite { n: 10 }))
    }
    except {
        print("exception")
    }
    return 0
}
"#,
    )
    .expect("écriture du source");
    let build = Command::new(env!("CARGO_BIN_EXE_nova"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("lancement de nova build");
    let _ = fs::remove_file(&source);
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&binary).output().expect("exécution");
    let _ = fs::remove_file(&binary);
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "lu 7 \ndrop 5 \ngarde 5 \ndrop 10 \nexception \ndrop 9 \ndrop 7 \n"
    );
}
