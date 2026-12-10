# New tools

The running list of the tools Developer is to gain, as each is decided. Where it started from
is [`NEW_TOOLS_INIT.md`](NEW_TOOLS_INIT.md). None of these is built, but `list_providers`.

A template and what is made from it are made separately: first the template, then an instance
of it.

| Tool | What it does |
|---|---|
| `create_agent_template` | Makes an agent template |
| `create_agent_instance` | Makes an agent from an agent template |
| `get_agent_template` | One agent template |
| `get_agent_instance` | One agent |
| `list_agent_templates` | The agent templates, a page at a time |
| `list_agent_instances` | The agents, a page at a time |
| `delete_agent_template` | Deletes an agent template |
| `delete_agent_instance` | Deletes an agent |
| `get_agent_instance_self` | The calling agent itself, as `get_agent_instance` answers one |
| `create_standalone_tool_template` | Makes a standalone tool template |
| `create_standalone_tool_instance` | Makes a standalone tool from a standalone tool template |
| `get_standalone_tool_template` | One standalone tool template |
| `get_standalone_tool_instance` | One standalone tool |
| `list_standalone_tool_templates` | The standalone tool templates, a page at a time |
| `list_standalone_tool_instances` | The standalone tools, a page at a time |
| `delete_standalone_tool_template` | Deletes a standalone tool template |
| `delete_standalone_tool_instance` | Deletes a standalone tool |
| `attach_standalone_tool_instance` | Attaches a standalone tool to an agent |
| `detach_standalone_tool_instance` | Detaches a standalone tool from an agent |
| `get_tool_instance_developer` | The Developer tool the calling agent is using |
| `get_dependency_tool` | One dependency tool |
| `list_dependency_tools` | The dependency tools, a page at a time |
| `exec` | Runs a command in a container, and answers its result |
| `api_request` | One HTTP request to a tool's API |
| `frontend_request` | One HTTP request to a tool's frontend |
| `get_image_info` | What an image's `DIVERGE.md` states of it, but for its schema and its text |
| `get_image_readme` | The text of an image's `DIVERGE.md` |
| `get_image_schema` | The schema of the arguments an image takes |
| `message_agent_chat` | Sends an agent a chat message |
| `message_agent_structured_decision` | Sends an agent a structured decision |
| `logs` | Reads the log of an agent, a standalone tool or a dependency tool |
| `list_databases` | The databases of what the caller owns, a page at a time |
| `query_database` | Runs SQL in one of them, and answers the rows or puts them into a table of another |
| `delete_database` | Deletes one of them |
| `list_requests` | The requests made by what the caller owns, a page at a time |
| `answer_request` | Answers one of them |
| `list_providers` | The providers, a page at a time |

- Every list is paged with `after`, `before` and `count`.
- Standalone tools and dependency tools are separate. A dependency tool is not made here and
  has no template or instance of its own to make: an agent declares it, and the daemon runs it.
  It is named by its template's id and its owner.
- Nothing deletes a dependency tool: it goes when no agent declares it any more.
- `list_dependency_tools` may name an agent, which the caller must own. It then lists only that
  agent's dependency tools: its own, and the shared ones it declares, though other agents share
  them. With no agent named, it lists every dependency tool once: a shared one is not repeated
  for each agent that declares it.
- `exec` names where the command runs: an agent, by its template and index; a standalone tool,
  by its template and index; or a dependency tool, by its template and, optionally, its owner.
  It runs the command and answers the result, and that is all it does.
- `api_request` and `frontend_request` name the tool, a standalone tool by its template and
  index or a dependency tool by its template and its owner, and then the request as curl would:
  `method`, `path`, `headers`, `body`. Each answers the status, the headers and the body.
- They are plain HTTP. A WebSocket is not supported yet, and gRPC cannot be: the daemon carries
  a status, headers and a body to a tool, and no trailers.
- The three `get_image_` tools read one image's `DIVERGE.md`, by its digest. It is three tools
  because the schema and the text are long: `get_image_info` answers everything else it states.
- They are for any image, and not only one the calling agent owns. Everything else here is for
  what the caller owns.
- `logs` is the daemon's own `logs` request, member for member: `of`, `logs_index_from`,
  `logs_index_to`, `created_from`, `created_to`, `include` or `exclude`, `last` and `count`. It
  has no `watch`. `of` is required, and names something the caller owns.
- **A dependency tool is the caller's where it is attached to an agent the caller owns**, whenever
  and by whomever that tool was first started.
- **A database is the caller's where it is the database of something the caller owns**: an agent,
  a standalone tool, or a dependency tool. Ownership follows the chain: an agent owns the agent
  it made, and so the dependency tool that agent declares, however long that tool has been
  there, and so that tool's databases.
- `query_database` runs SQL in one database. Optionally it names a **target**: another database
  the caller owns, and a table name. The query's result then goes into a new table of that name
  in the target, and is not answered. A table of that name already there is an error, and
  nothing is done. It is how data is carried from one version's database to the next: the
  result is put beside the new tables, and a second query moves it into them.
- `list_requests` and `answer_request` are for the requests made **by** something the caller
  owns, by the same ownership as everything here, and for no other request.
- As the daemon stands, a request is told only to whom it was made of. So Developer hears, and
  can answer, a request of an owned thing only where that thing made it of Developer too, among
  whom it asked. One made of a person alone is seen in its maker's log, and is not Developer's
  to answer.
- `attach_standalone_tool_instance` and `detach_standalone_tool_instance` take an agent the
  caller made, or the caller itself, and no other agent.
- `get_tool_instance_developer` answers this Developer tool whichever way the agent has it: as a
  standalone tool attached to it, or as a dependency tool it declares.
- `list_providers` is the one Developer has, paged with `after`, `before` and `count`.
