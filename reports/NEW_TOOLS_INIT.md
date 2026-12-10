# New tools, as first proposed

The tools proposed for Developer in [`TOOLS.md`](TOOLS.md) that are not built. This is the
starting list, as it stood on 2026-12-10. The running list is [`NEW_TOOLS.md`](NEW_TOOLS.md).

| Tool | What it does |
|---|---|
| `deploy_agent` | Makes an agent from an image digest |
| `deploy_tool` | Makes a standalone tool and attaches it |
| `attach_tool`, `detach_tool` | Attaches or detaches one of the caller's tools |
| `list_deployments` | What the caller deployed, and what those created |
| `get_deployment` | One in full: state, error, usage, URL |
| `restart_deployment` | Ends a container so its next start is seen |
| `delete_deployment` | Deletes one, with what it created |
| `describe_providers` | Providers with what each offers |
| `read_image_document` | An image's `DIVERGE.md` by digest |
| `dependency_template_id` | The id that names a dependency tool |
| `message_agent` | Sends a chat message; answers the agent's log for it |
| `ask_structured_decision` | Sends a decision; answers the agent's answers |
| `read_log` | An agent's or a tool's log, with a wait |
| `exec` | Runs a command in a deployed container |
| `fetch` | One HTTP request to a tool's API, frontend or public door |
| `list_databases` | Databases of the caller's deployments |
| `query_database` | Runs one SQL statement in one |
| `delete_database` | Deletes one nothing uses |
| `ask_person` | Asks a person, or a tool, and waits |
| `list_requests` | Requests made of this Developer tool |
| `answer_request` | Answers a pending one |
| `answer_next_request` | Sets the answer to the next request in advance |
| `whoami` | Developer's own id, and the caller's |
| `delete_registry_repository` | Deletes a test's registry repository |
| `run_in_image` (sandbox) | Runs a command in an image, for unit tests |
