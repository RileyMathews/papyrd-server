use laravel::foundation::ApplicationBuilder;

pub fn configure() -> ApplicationBuilder {
    crate::app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("BCRYPT_ROUNDS", "4"), ("SESSION_DRIVER", "memory")])
}
