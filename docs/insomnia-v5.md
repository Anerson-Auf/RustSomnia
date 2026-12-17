# Import an Insomnia v5 collection

Use the file importer with Ctrl+Shift+I. Select an Insomnia v5 collection or a design document with a collection. Inspect the selected endpoints and skipped count before saving to a new workspace.

RustSomnia keeps the order of requests within each folder and of sibling folders. It assigns new local IDs. Repeated names are allowed. The importer supports HTTP text, JSON, URL-encoded and text multipart bodies, parameters, headers, Basic, Bearer and API key credentials. Check inherited authorization before sending.

Base variables are copied into child environments and local overrides take precedence. Folder values use separate variable names so they stay out of request URLs and bodies. Imported variables are marked secret. Request literals may still be readable in SQLite.

The skipped count includes unsupported requests, active scripts and unsupported structured variable values. The importer never executes scripts or reads referenced files. It does not import cookies, request history, custom template tags, certificates or the specification editor. Inspect templates before sending.

[Insomnia export formats](https://developer.konghq.com/insomnia/import-export/)

## Export a template

In the command palette choose Export Insomnia v5 template. The YAML file follows the [Insomnia v5 collection format](https://github.com/Kong/insomnia/blob/core%4013.5.0/packages/insomnia/src/common/__fixtures__/insomnia-v5-collection-properties/collection.yaml). It contains saved HTTP requests, nested folders and an empty base environment with variable names. Repeated exports of the same workspace use the same resource IDs.

Literal addresses, query names and values, header values, bodies and credentials become variables. Form bodies use one variable for the payload. Streams and requests that read files are omitted. Choose Hide names unless the request and folder names are safe to share. Review variable names before sharing, then fill in the environment in the destination client.

## Re-export an imported collection

RustSomnia always assigns fresh local database IDs. For v5 templates, the desktop remembers canonical 32-digit lowercase hexadecimal Insomnia IDs for the workspace, base environment, folders and HTTP requests. Exporting from the same installation reuses these IDs and removes the extra root folder created by the importer when it remains the only root. This also lets a recipient correlate revisions even when you hide names. Missing, custom and invalid IDs get new stable IDs derived from local records.

The mapping belongs to the desktop profile. It does not travel through Git Sync. The template still contains only one empty base environment.
