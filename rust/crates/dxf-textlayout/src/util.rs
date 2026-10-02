pub fn fail<T>(name: &str) -> Result<T, String> {
    Err(name.to_string())
}
