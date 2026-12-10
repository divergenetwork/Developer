# New tools

The running list of the tools Developer is to gain, as each is decided. Where it started from
is [`NEW_TOOLS_INIT.md`](NEW_TOOLS_INIT.md). None of these is built.

A template and what is made from it are made separately: first the template, then an instance
of it.

| Tool | What it does |
|---|---|
| `create_agent_template` | Makes an agent template |
| `create_tool_template` | Makes a tool template |
| `create_agent_instance` | Makes an agent from an agent template |
| `create_tool_instance` | Makes a tool from a tool template |
| `get_agent_template` | One agent template |
| `get_tool_template` | One tool template |
| `get_agent_instance` | One agent |
| `get_tool_instance` | One tool |
| `list_agent_templates` | The agent templates, a page at a time |
| `list_tool_templates` | The tool templates, a page at a time |
| `list_agent_instances` | The agents, a page at a time |
| `list_tool_instances` | The tools, a page at a time |

- Every list is paged with `after`, `before` and `count`.
- `list_tool_instances` takes a filter for the kind of tool: standalone tools, dependency tools,
  or both in one list.
