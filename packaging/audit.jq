# From the report of `cargo audit --json` to the text of an issue.
if .vulnerabilities.count == 0 then "No library has a known hole."
else
  .vulnerabilities.list[]
  | "- **\(.package.name) \(.package.version)**: \(.advisory.title) ([\(.advisory.id)](https://rustsec.org/advisories/\(.advisory.id))). "
    + (if .versions.patched == [] then "There is no fixed version yet." else "Fixed in \(.versions.patched | join(", "))." end)
end
