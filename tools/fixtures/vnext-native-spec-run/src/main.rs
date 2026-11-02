fn main() {
    match fret_vnext_native_spec_downstream::run_counter() {
        Ok(fret::application::RunOutcome::Exited) => println!("native Spec: Exited"),
        outcome => {
            eprintln!("native Spec: {outcome:?}");
            std::process::exit(1);
        }
    }
}
