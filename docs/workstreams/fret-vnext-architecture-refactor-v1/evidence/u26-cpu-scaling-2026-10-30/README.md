# U26 injected-backend CPU scaling evidence

The [progress note](../../U26_PROGRESS_2026-10-30_CPU_SCALING.md) records observed structural
costs and scope. `raw-validation.zip` preserves the first trial with an incorrect teardown
boundary and the corrected explicit-exit trial, with source, raw commands/output, structured
receipts, standard DHAT profiles and independent review plus correction. `manifest.json` hashes
each entry and the ZIP; raw samples are kept in the archive rather than repeated in the index.

Each trial exercises 100/1,000/10,000 requested rows once, with the actual UI/layout/paint path
and an injected backend. The corrected trial passes all clean final exits. Its local edit writes
408/4,008/40,008 actual mounted records and invokes both root and child render once at every scale.
No actual-GPU, release timing, exclusive owner allocation, full-schema DHAT validation or complete
U26 admission is claimed. The first trial's retained runtimes must not be called a clean exit or
a framework leak. Executable/source identities and known provenance omissions remain explicit.
