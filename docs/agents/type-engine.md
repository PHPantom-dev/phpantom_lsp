# Type Engine and Name Resolution

Rules for changing how types, members, or names resolve, and for any
diagnostic that depends on them.

- **One resolution path.** The shared type engine lives under
  `src/type_engine/`. `type_engine/resolver/` resolves a subject
  expression to a `ClassInfo`, and `type_engine/variable/forward_walk/`
  is the forward walker that answers "what is the type of this expression
  here?". It is shared by diagnostics, hover, go-to-definition, and
  signature help, not just completion. `completion/` holds
  completion-specific code only. Do not build a second type-resolution
  path: if the shared one lacks a capability, add it there.
- **No diagnostic suppression.** Every diagnostic the LSP emits must be
  grounded in correct type resolution. Hiding a false positive by
  suppressing the diagnostic, adding a special-case exclusion, or falling
  back to a less-accurate resolver that happens to return empty results is
  **forbidden**. A no-op tool has zero false positives too. The goal is an
  accurate type engine, not a low error count. If a diagnostic fires
  incorrectly, fix the type resolution that feeds it. If the fix is too
  complex for the current task, file a bug instead of suppressing the
  symptom.
- **Feature precedence.** Class own members > trait members > parent
  chain > mixins. This is PHP's actual resolution order.
- **Check resolutions, not just diagnostics.** A type-engine change can
  send a call to a different declaration without changing a diagnostic.
  Compare `analyze --resolutions` dumps as described under
  [Testing](../CONTRIBUTING.md#testing).
- **A framework's own types are wrong or vague?** That is usually an
  override stub, not Rust. See
  [Correcting a framework's types](../CONTRIBUTING.md#correcting-a-frameworks-types).

## Resolve each class name once, by the rule for where it was written

A name written in the file, in code or in a docblock, follows PHP's rule:
the imports, else the current namespace, never a global class. A name the
engine already resolved is an exact FQN. Read
[Source Names and Resolved Names](../ARCHITECTURE.md#source-names-and-resolved-names)
before choosing a class loader.

The mistakes that keep recurring:

- Handing a resolved FQN back to the source loader or
  `resolve_code_class_name`.
- Building `Foo\Bar::X` text from a resolved name without a leading `\`.
- Reading another file's text (a callee's parameter defaults, a constant
  initializer) with the call site's loader.
- Identifying a class by `ClassInfo::name` or `find_class_by_name` instead
  of its FQN.

Test name-resolution changes with a global class and a namespaced class
that share a short name, with and without an import, and from a caller in a
different namespace than the declaration.
