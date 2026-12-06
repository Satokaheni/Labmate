// This member's test binary dies before it reports a result, like a test binary that
// cannot load a shared library.
#[cfg(test)]
mod tests {
    #[test]
    fn crashes() {
        std::process::abort();
    }
}
