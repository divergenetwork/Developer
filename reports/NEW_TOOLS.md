# New tools

The running list of the tools Developer was to gain, as each was decided. Where it started from
is [`NEW_TOOLS_INIT.md`](NEW_TOOLS_INIT.md).

**All 37 are built**: see [As built](#as-built) for what was settled in the
building. None has been run against a civilization.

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
  has no template or instance of its own to make: an agent declares it, and the civilization runs it.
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
- They are plain HTTP. A WebSocket is not supported yet, and gRPC cannot be: the civilization carries
  a status, headers and a body to a tool, and no trailers.
- The three `get_image_` tools read one image's `DIVERGE.md`, by its digest. It is three tools
  because the schema and the text are long: `get_image_info` answers everything else it states.
- They are for any image, and not only one the calling agent owns. Everything else here is for
  what the caller owns.
- `logs` is the civilization's own `logs` request, member for member: `of`, `logs_index_from`,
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
- As the civilization stands, a request is told only to whom it was made of. So Developer hears, and
  can answer, a request of an owned thing only where that thing made it of Developer too, among
  whom it asked. One made of a person alone is seen in its maker's log, and is not Developer's
  to answer.
- `attach_standalone_tool_instance` and `detach_standalone_tool_instance` take an agent the
  caller made, or the caller itself, and no other agent.
- `get_tool_instance_developer` answers this Developer tool whichever way the agent has it: as a
  standalone tool attached to it, or as a dependency tool it declares.
- `list_providers` is the one Developer has, paged with `after`, `before` and `count`.

## As built

What the building settled, beyond the decisions above. The tool's own document,
[`Developer/.diverge/DIVERGE.md`](../Developer/.diverge/DIVERGE.md), is the reference.

**How Developer reaches what it acts on**

- A grant cannot say "what I made". Developer puts one tag of its own on what it acts on,
  `developer-` and the first sixteen characters of its own template's id, and holds its grants
  over that tag.
- To tag a dependency tool or a database, which it never made, it holds leave to put that tag on
  any agent, tool, template, dependency tool and database on the civilization. That is wide. Its own
  check of whose a thing is, made before every tagging, is what stands between a caller and what
  is not the caller's.

**Ownership**

- Kept in one table, `made`, in the image's database, beside `sandboxes` and `images`.
- A template is named by its content, so two agents may own the same one. It is deleted from the
  civilization only by its last owner, and only where Developer created it.
- An instance always has a name: the one given, or one Developer makes up. The civilization answers a
  creation with no index, so each is made under its name, tagged, and read back by it.
- A making that died part way is deleted at the next list.
- The caller owns itself for `attach_`, `detach_` and `get_agent_instance_self` only.
- A sandbox is not among the standalone tools listed. A puppet is not the caller's.

**How a thing is named**

- `exec`, `logs`, the request tools and the database tools name a thing as the civilization's `logs`
  does: `{"type": "agent" | "standalone_tool" | "dependency_tool", "template", …}`, with `index`,
  or with `owner` for a dependency tool.
- The member that carries it is `in` for `exec`, `tool` for the two HTTP tools, and `of` for
  `logs` and for a database.

**Limits that were not discussed, and were set**

| Tool | Limit |
|---|---|
| `exec` | `timeout_seconds` is optional; each output is answered up to 1 MiB |
| `api_request`, `frontend_request` | the body answered is up to 1 MiB; a body sent may be text or base64 |
| `logs` | none added: `last` and `count` bound it |
| `query_database` | no parameters; 500 rows where `max_rows` is absent, and 1 MiB of values |
| `list_requests`, `answer_request` | each call listens until nothing has come for 750 ms, and for 5 s at most |

**Messages**

- Both tools send only. `text` is a shorthand for one text content block.

**Databases**

- A database is named by `of` and `scope`: `instance`, `template` or `image`.
- One never opened is listed with `made` false. It is not made from here.
- A query's `target` is `{database, table}`. The table is made from the query's own column
  names and types, and the rows cross in Postgres's binary copy form, in one transaction with
  the making of the table.
- A column of a type that is the source database's own is refused, and the error says to cast
  it. The table made is an ordinary one, and the caller drops it.

**Requests**

- A request has one answer, and one listen is open at a time: a second call waits for the first.

**Usage trackers, added after the list was built**

- Five more tools: `start_usage_tracker`, `stop_usage_tracker`, `get_usage_tracker`,
  `list_usage_trackers` and `list_usage_samples`. Developer has 57.
- A tracker asks the civilization for the memory and the disk of one thing the caller owns, every 5
  seconds and no other interval, for `duration_seconds`, at most 3600. Each answer is kept as a
  sample in the database.
- The statistics, of each count: samples, min, max and when, mean, p50, p95, first and last,
  what the thing was allotted, and the peak as a part of that.
- One thing has one running tracker of an agent's; an agent has at most 16 running, and keeps
  its last 100 ended.
- While one runs, Developer holds a list open on the civilization, so that its own container is not
  stopped as idle. A tracker that was running when the container stopped goes on at its next
  start.

**What is tested, and what is not**

- Unit tests cover every tool's parameters, whose a thing is, the delete rules, the answers'
  shapes and paging.
- SQL tests run against a throwaway Postgres: the `made` table, and `query_database` with a
  target between two real databases, over the same stream adapter the civilization's connection uses.
- **No tool here has been run against a civilization.** Every civilization request they make is unrun.
