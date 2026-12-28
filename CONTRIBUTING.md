# Status

This is a work in progress. The parser covers the syntax of Octave 8.4, and there is an extension for VS Code that isn't published yet. See the [README](README.md) for the features of the server.

# Testing

`cargo test` runs all the tests. If you have Octave installed, you can also check that there are no errors in the files that come with it:

```sh
OCTAVE_CORPUS=/usr/share/octave cargo test -p ast -- --ignored corpus
```
