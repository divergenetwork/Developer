---
{
  "type": "agent",
  "name": "scaffold-agent",
  "description": "A starting point for a Diverge agent: no model, fixed words, and every thing an agent can do.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments an agent of this image is made with.",
    "type": "object",
    "properties": {
      "greeting": {
        "description": "What the agent's greeting begins with. Absent, `Hello`.",
        "type": "string",
        "default": "Hello"
      },
      "dependencies": {
        "description": "The tools the agent depends on: each a tool image, with what a\ntool of it gets and is made with. The daemon deploys them for\nthe agent when it starts, and serves them to it beside the\ntools attached to it. Absent, none.",
        "type": "array",
        "items": {
          "$ref": "#/$defs/Template"
        },
        "default": []
      }
    },
    "additionalProperties": false,
    "$defs": {
      "Template": {
        "description": "One tool container an agent's program depends on: everything the\ncaller needs to deploy it that the tool's image does not say for\nitself, as fields and not as words. A tool container depends on\nnothing.\n\nA [`Container`](crate::shared::containers::request::Container) is an\nimage, two limits, mounts and arguments. The image and the\narguments are here, member for member. The limits are the image's\nown — the `memory` and the `disk` of its\n[document](crate::shared::containers::info::Document) — and what\nthis adds to each. The mounts are of two kinds, and a declaration\nmay name both:\n\n1. **The caller's volumes.** A [`provider`](Self::provider) the\n   tool runs on with the volumes of it the tool mounts, and files\n   and directories of providers' volumes served live over FUSE —\n   [`fuse_file_mounts`](Self::fuse_file_mounts) and\n   [`fuse_directory_mounts`](Self::fuse_directory_mounts) — each\n   named as a daemon's own tool template names it.\n2. **The agent's own files and directories.**\n   [`agent_fuse_file_mounts`](Self::agent_fuse_file_mounts) and\n   [`agent_fuse_directory_mounts`](Self::agent_fuse_directory_mounts),\n   each a path in the agent container served live at a path in the\n   tool container: the caller serves the agent container, a\n   `containers::fuse_serve` of the path, and mounts the tool, a\n   `fuse::mount` answered from it.\n\n# What the image says, and this does not\n\nThe image is a tool's: its document's `type` is `tool`, and a\ndeclaration of an agent's image is the registration's error. The\nsame image may be made into a standalone tool as well, from a tool\ntemplate; that is no bar to declaring it here. That document, and\nnot this, says:\n\n1. How the tool is kept running, its\n   [`mode`](crate::shared::containers::info::Mode): lazy or eager.\n2. How far it is shared, its\n   [`scope`](crate::shared::containers::info::Scope): one per\n   agent, or one for all.\n3. The memory and the disk it needs.\n\nSo two agents that declare one image declare one kind of tool, and\nno declaration says of an image what the image does not.\n\n# The agent's mounts are a lazy tool's of one agent\n\nAn agent mount is the declaring agent's own path, so there must be\none agent whose path it is, and that agent's run must be the\ntool's: only an image whose `mode` is `lazy` and whose `scope` is\n`instance` is declared with any. A declaration that names an agent\nmount of an image of any other mode or scope is the registration's\nerror.\n\n# The volumes are any tool's\n\nA provider and a volume mount are declared of an image of any\nmode and any scope. The rules, each the registration's error where\nit is not kept:\n\n1. **A provider only with volume mounts.** A\n   [`provider`](Self::provider) with no volume mount is refused. A\n   tool that names a provider runs on it and on no other; a tool\n   that names none runs where the caller chooses.\n2. **What is named exists.** The provider, and the provider of\n   every FUSE mount, is one the caller knows; every volume named is\n   one its provider lists when the agent registers; every volume is\n   served as the mount asks; and a mount of a volume on another\n   daemon names a record the caller has.\n3. **No permission is asked.** Naming a volume here takes no\n   `mount` over it, and naming another daemon's takes no `relay`\n   over its record: a declaration is the image's, and is deployed\n   as declared.\n4. **Held while declared.** A volume, a provider and another\n   daemon's record that the template names are in use for as long\n   as some agent's latest registration declares the template, and\n   none is deleted until no agent's does: an agent that registers\n   again without it, or is deleted, declares it no longer.\n\nWhat the tool may ask of the caller is not here: the tool's own\nprogram declares it at its registration, every time it starts, as a\nstandalone tool's does — see the `permissions` of the\n[`register`](crate::container_proxy::inside::register) answer.\n\nThere are no instructions: everything the caller deploys is a\nfield, and the caller needs no prose to choose it. The daemon's\nown tool templates are another thing: a record the daemon keeps,\nnamed by a hash, made by a request, of a tool's image, run as a standalone tool;\nthis is what an agent's program declares and a caller deploys.\n\nThere is no name. A dependency is named by its ID: the lowercase\nhexadecimal SHA-256 of its [`canonical`](crate::shared::canonical)\nbytes — this template as compact JSON, absent members omitted, the\nimage's `references` absent too, every object key sorted at every\ndepth, the `arguments` and the mounts included — sixty-four characters, which the caller computes over\n[`hashed`](Self::hashed). Two declarations with one id are one\ndependency, and a list that declares one twice is refused; the same\ntemplate deployed for the same agent, on whatever provider, is the\nsame dependency, and the same template declared under the same\nscope key, by whatever agent, is the same tool. The caller labels\nthe tool's MCP tools by the id when it merges lists, and the\nprogram knows which tool serves each by the keys under `_meta`, see\n[`shared::mcp`](crate::shared::mcp).",
        "type": "object",
        "properties": {
          "image": {
            "description": "The image: a digest and its references, as a\n`containers::tools::run` request names one. A dependency tool's.",
            "$ref": "#/$defs/Image"
          },
          "extra_memory": {
            "description": "The memory the tool container has beyond what its image says it\nneeds, in bytes. `0` gives it what the image needs and no more.\nThe container's limit is the image's own `memory` and this,\nsummed: a sum past 2 to the power 64 less 1 is the\nregistration's error.",
            "type": "integer",
            "format": "uint64",
            "minimum": 0
          },
          "extra_disk": {
            "description": "The bytes the tool container may write beyond what its image\nsays it needs. `0` gives it what the image needs and no more.\nThe container's limit is the image's own `disk` and this,\nsummed, as [`extra_memory`](Self::extra_memory) is.",
            "type": "integer",
            "format": "uint64",
            "minimum": 0
          },
          "arguments": {
            "description": "The arguments the tool container is registered with — the\n`arguments` of the run request that makes it, verbatim."
          },
          "provider": {
            "description": "The one provider the tool container runs on, and the volumes of\nthat provider it mounts: see [`Provider`]. Named only with at\nleast one volume mount. Absent, the caller chooses a provider\nat each start, and the tool mounts no volume of one directly.\nAbsent from the JSON when absent here.",
            "anyOf": [
              {
                "$ref": "#/$defs/Provider"
              },
              {
                "type": "null"
              }
            ]
          },
          "fuse_file_mounts": {
            "description": "Files of providers' volumes served live across the caller,\nmounted one each over FUSE into the tool container: see\n[`FuseMount`]. Of an image of any mode and scope. Absent when\nempty.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/FuseMount"
            }
          },
          "fuse_directory_mounts": {
            "description": "Directories of providers' volumes served live across the\ncaller, mounted one each over FUSE into the tool container: see\n[`FuseMount`]. Of an image of any mode and scope. Absent when\nempty.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/FuseMount"
            }
          },
          "agent_fuse_file_mounts": {
            "description": "Files of the agent container served live into the tool\ncontainer, one each over FUSE: see [`Mount`]. The agent's path\nnames a file; the tool's path is where it appears. Only of an\nimage whose `mode` is `lazy` and whose `scope` is `instance`.\nAbsent when empty.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Mount"
            }
          },
          "agent_fuse_directory_mounts": {
            "description": "Directories of the agent container served live into the tool\ncontainer, one each over FUSE: see [`Mount`]. The agent's path\nnames a directory, whose whole tree the tool sees; the tool's\npath is where it appears. Only of an image whose `mode` is\n`lazy` and whose `scope` is `instance`. Absent when empty.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Mount"
            }
          },
          "expose": {
            "description": "What of the tool is reached at a public URL: see\n[`expose`](crate::daemon::expose). Of an image of any mode and\nscope. Open for as long as some agent's latest registration\ndeclares the template. Absent when empty.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Expose"
            }
          }
        },
        "required": [
          "image",
          "extra_memory",
          "extra_disk",
          "arguments"
        ]
      },
      "Image": {
        "description": "The image, by its manifest digest and the references under which\nits bytes may be fetched — what\n[`images::read`](crate::provider::endpoints::images::read::client::request::Frame)\nasks about, so a read scope that came back held names an image a\nrun can ask for, with nothing to translate between them. The same\nvalue is the whole of the shared\n[`oci::has`](crate::shared::containers::oci::has) request a\nprovider asks a caller on a run, and the image every\n[`oci::prove`](crate::shared::containers::oci::prove) ask on a\nscope naming it is over.\n\n# The digest is the image\n\nA digest cannot be repointed at different content, so an image\nmeans the same bytes every time, wherever they come from. That is\nthe whole of what the wire asserts: the provider runs the image\nthe digest names and no other. The references are not the image:\nthe same bytes sit under different names on different registries,\nand an id that hashes an image hashes it with none — see\n[`hashed`](Self::hashed).\n\n# Where the bytes come from\n\nA provider looks in the caller's own Store first, by digest alone —\nthe images the caller\n[built](crate::provider::endpoints::images::build) or\n[pushed](crate::provider::endpoints::images::push) on it, and no\nother caller's. Failing that it asks any referenced registry its\nown policy lists, with the credential it holds for it, and ignores\na reference naming one it does not; and failing that it takes the\nimage from the caller — asking on the run scope whether the caller\nholds it, naming this image, and, when it does, for its manifest\nand blobs, then for the proof that it holds it, see\n[`oci`](crate::shared::containers::oci). The order, and which\nanswered, is stated on\n[`Source`](crate::shared::containers::response::Source), which the\nrun's answer carries. A caller need not hold what it names; one\nthat does answers so when asked.",
        "type": "object",
        "properties": {
          "digest": {
            "description": "The manifest digest, `<algorithm>:<hex>`.\n\nWhat identifies the image: a runtime hashes what it pulls, so\na source serving other bytes under it fails before anything\nruns.",
            "type": "string"
          },
          "references": {
            "description": "Where the bytes may be fetched, each a registry and a path\nthere: see [`Reference`]. Absent when there are none, and then\nthe provider has only what it holds and what the caller holds.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Reference"
            }
          }
        },
        "required": [
          "digest"
        ]
      },
      "Reference": {
        "description": "One place the bytes an image's digest names may be fetched from: a\nregistry, and the repository path there. A reference locates and\ndoes not identify — the digest does — so an image may carry none,\none or several, and two images with one digest are one image\nwhatever each lists. A provider asks a referenced registry only\nwhere its own policy lists that registry, with the credential it\nholds for it, and ignores a reference naming one it does not.",
        "type": "object",
        "properties": {
          "registry": {
            "description": "The registry's host, as a reference names it before its first\n`/`: `docker.io`, `ghcr.io`, `registry.example.com:5000`. No\nscheme and no path.",
            "type": "string"
          },
          "name": {
            "description": "The repository path at that registry — `library/nginx`,\n`myorg/myimage`. No host and no tag: the image is\n`<registry>/<name>@<digest>` there.\n\nIt lands in a reference by concatenation wherever a provider\npulls from, so a provider refuses one that is not a repository\npath and normalizes nothing.",
            "type": "string"
          }
        },
        "required": [
          "registry",
          "name"
        ]
      },
      "Provider": {
        "description": "Pin every agent, or every tool, made from a template to one\nprovider, and mount that provider's volumes in each. Named on a\n[template](crate::daemon::template::Template), and fixed with it.\n\nA volume is a provider's own: named in that provider's listing,\nkept on that provider's disk, and meaning nothing to any other.\nSo a container that mounts volumes can run on one provider only,\nthe one the volumes belong to, and this is where a template says\nso — the provider by its [`Identity`], as the daemon knows it, and\nthe mounts by that provider's names. A template without one leaves\nthe provider to the create, which names it by its identity alone,\nits volume mounts beside it: see\n[`Inner`](crate::daemon::create::Inner).\n\n# The identity is the daemon's\n\nThe same object the agent's log names a provider by, in an\n[`active`](crate::daemon::agent_log::Active)\nitem: its `(issuer, subject)`. A provider the daemon does not\naccept by that identity is the template create's error.",
        "type": "object",
        "properties": {
          "identity": {
            "description": "Which provider. See [`Identity`].",
            "$ref": "#/$defs/Peer"
          },
          "volume_mounts": {
            "description": "Volumes of that provider, made visible inside the container.\n\nOrdered, and applied in order. See [`VolumeMount`] for how one\nis named without a host path; the `volume_name` is a name in the\ndaemon's listing from THAT provider. No mount's path, in any\nlist of the template or of a create from it, is a prefix of\nanother's: mounting INTO a directory the image owns is the\npoint, and mounts stacking on each other is not. Empty is the\ntemplate create's error: a template names a provider only for\nthe volumes of it that it mounts. Every volume named is one the\nprovider lists when the template is made, and the template\nholds it from then until the template is deleted: no volume a\nlive template names is deleted.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/VolumeMount"
            }
          }
        },
        "required": [
          "identity"
        ]
      },
      "Peer": {
        "description": "The identity the other end's token established: its issuer and its\nsubject, as its [`Authenticator`](super::Authenticator) verified\nthem.\n\nThe one identity of every party: a daemon's account, a provider a\ndaemon is connected to, a daemon a provider serves. On the wire, as\nJSON, `{\"issuer\": …, \"subject\": …}`.",
        "type": "object",
        "properties": {
          "issuer": {
            "description": "The token's `iss`.",
            "type": "string"
          },
          "subject": {
            "description": "The token's `sub`.",
            "type": "string"
          }
        },
        "required": [
          "issuer",
          "subject"
        ]
      },
      "VolumeMount": {
        "description": "A volume of the provider the agent is pinned to, mounted into the\nagent's container. Named on the create's\n[`Provider`](super::Provider), never on the create itself: a\nvolume is one provider's, and so is an agent that mounts one. A\nvolume of any other provider reaches the container as a\n[`FuseMount`](super::FuseMount), served across by the daemon.\n\nHost side first, then the container side — source before\ndestination, the order a mount reads in everywhere else.\n\n# Why the host side is a name and an offset\n\nBecause a host path is not something a caller is allowed to\nstate. [`volume_name`](Self::volume_name) is a volume's name as it\nwas published, and [`volume_relative_path`](Self::volume_relative_path)\ndescends from wherever that maps to — so a caller reaches a\nsubdirectory of something it was offered, and nothing else. A\nname is resolved and then descended, never validated: a caller\ncannot escape upward, because there is no component it can write\nthat means \"up\" — the offset is components, and `..` is a name,\nnot an instruction.\n\n# What becomes of the changes is the volume's\n\nNot here. Whether what the container writes into the volume is in\nthe volume when the container ends, discarded with the container,\nor refused inside it is the volume's own [`Mode`], stated when the\nvolume was made and changed only by an edit of it — the same for\nevery container that mounts it, and not a mount's to say; a mount\nonly states which mode it means the volume to have. So is how\nmany may hold it: any number of containers and FUSE serves for an\nephemeral or a read-only volume, one at a time for a persistent\none.",
        "type": "object",
        "properties": {
          "volume_name": {
            "description": "Which volume, by the name the provider's listing gives it.\nNaming it takes the `mount` grant over it: see\n[`grant`](crate::daemon::grant).",
            "type": "string"
          },
          "volume_relative_path": {
            "description": "How far into that volume to start, as path components\nrelative to it.\n\nEmpty mounts the volume itself, which is the common case;\nanything else mounts a subdirectory of it.",
            "type": "array",
            "items": {
              "type": "string"
            }
          },
          "volume_mode": {
            "description": "The mode the volume is meant to be in: `persistent`, it keeps\nwhat is written into it; `ephemeral`, every change is discarded\nafterwards, with the container or with the FUSE serve; `read_only`,\nnothing changes it. The mode is the volume's own, on its\nprovider — its listing reports it,\n[`volumes::create`](crate::provider::endpoints::volumes::create)\nstates it and\n[`volumes::edit`](crate::provider::endpoints::volumes::edit)\nchanges it; see [`Mode`] — and this states which mode this\nmount means the volume to have. The daemon sends it to the\nprovider with the mount, and a volume in another mode refuses\nthe run — or, for a mount served across providers, its FUSE serve —\nwhich is the agent's or tool's start error; nothing changes a\nvolume's mode but a `volumes edit`.",
            "$ref": "#/$defs/Mode"
          },
          "overlay_disk": {
            "description": "The most bytes the mount's own layer may hold, for an\nephemeral volume: present exactly when\n[`volume_mode`](Self::volume_mode) is `ephemeral`, absent\notherwise, and a mount that has it or lacks it the other way\nround is the create's error, as a\n[`FuseMount`](super::FuseMount)'s is. The daemon carries it\ninto the mount of the run it asks of the provider, so it is\nthat mount's rule: the provider sets the bytes aside for the\ncontainer's life, out of the one capacity the container's\n`disk` is set aside from, and refuses the run when it cannot;\nand a write inside the container that would take the layer\npast them fails. `0` is a volume nothing can be written into.",
            "type": [
              "integer",
              "null"
            ],
            "format": "uint64",
            "minimum": 0
          },
          "container_path": {
            "description": "Where it appears inside the container, as path components from\nthe container's root.\n\nEmpty means the root itself, which is refused — the image's\nown filesystem is there.",
            "type": "array",
            "items": {
              "type": "string"
            }
          }
        },
        "required": [
          "volume_name",
          "volume_relative_path",
          "volume_mode",
          "container_path"
        ]
      },
      "Mode": {
        "description": "What becomes of a change to a volume — kept, discarded, or never\nmade — and so who may hold the volume at once.\n\nA fact of the volume: stated by a\n[`create`](super::create::client::request::Frame::mode), reported\nby a [`listing`](super::list::server::response::Volume::mode),\nchanged only by an [`edit`](super::edit::client::request::Change::Mode)\nunder the exclusive hold, and never a mount's or a FUSE serve's to\nchange. Each STATES the mode it means the volume to have — a run's\nevery [mount](crate::shared::containers::request::VolumeMount::mode),\na [`fuse_serve`](super::fuse_serve)'s request — and a volume in another mode\nrefuses it,\n[`VolumeMode`](crate::shared::containers::response::VolumeMode), so\nthat every container that mounts the volume and every FUSE serve of it\nruns under the mode it meant, and the mode does not change under\nit.\n\n| mode | a container's writes | a FUSE serve's mutations | at rest ([`write`](mod@super::write)) | who may hold it |\n|------|----------------------|---------------------|--------------------|-----------------|\n| [`Persistent`](Self::Persistent) | in the volume when the container ends | in the volume | the file lands | up to any number of running containers at once, or ONE FUSE serve, never both |\n| [`Ephemeral`](Self::Ephemeral) | discarded with the container; every container starts from the volume as it is | taken into a layer of the FUSE serve's own, discarded at the finish; every FUSE serve starts from the volume as it is | the file lands | up to any number of containers and FUSE serves at once |\n| [`ReadOnly`](Self::ReadOnly) | refused inside the container | refused, [`ReadOnly`](crate::shared::containers::fuse::ack::Frame::ReadOnly) | the file lands | up to any number of containers and FUSE serves at once |\n\n# Many containers, or one FUSE serve\n\nA persistent volume may be mounted in any number of running\ncontainers at once — each may name it at several container paths\nin one run — and every one of them mounts the one volume: a\nchange any of them makes is in the volume for every other, as the\nvolume's filesystem makes it visible, and the order of changes\nmade at once is the filesystem's. It has at most one FUSE serve\nat a time, and never a FUSE serve beside a running container: a\nserve is the one writer of the volume's bytes, where a container\nis one of any number on one filesystem. An ephemeral or a\nread-only volume may be mounted in any number of running\ncontainers and served on any number of scopes at once, beside one\nanother. That is the MOST a mode allows; how much\nof it a provider does for each mode is its\n[`info`](crate::provider::endpoints::info)'s capability for the\nmode — `mount`, `fuse_serve`, `mount_many`, `fuse_serve_many`,\n`mount_and_fuse_serve` — and a run or a FUSE serve that would be\none holder more than the provider allows is refused: the run with\n[`VolumeMounted`](crate::shared::containers::response::VolumeMounted)\nor\n[`VolumeFuseServed`](crate::shared::containers::response::VolumeFuseServed),\nthe FUSE serve with its own\n[`Mounted`](super::fuse_serve::server::response::Frame::Mounted) or\n[`FuseServed`](super::fuse_serve::server::response::Frame::FuseServed).\nEither way, nothing examines, reads, writes, walks, resizes or\ndeletes a volume while anything holds it, and the run or the FUSE\nserve that would start meanwhile is refused as held.\n\n# On the wire\n\nOne postcard varint — `0` persistent, `1` ephemeral, `2` read\nonly — wherever a volume frame carries it; the strings\n`persistent`, `ephemeral` and `read_only` as JSON.",
        "oneOf": [
          {
            "description": "Every change is kept. Discriminant `0`.",
            "type": "string",
            "const": "persistent"
          },
          {
            "description": "Every change is taken and discarded afterwards: with the\ncontainer, or with the FUSE serve. Discriminant `1`.",
            "type": "string",
            "const": "ephemeral"
          },
          {
            "description": "No change is made. Discriminant `2`.",
            "type": "string",
            "const": "read_only"
          }
        ]
      },
      "FuseMount": {
        "description": "A file or a directory in a volume of some provider the daemon\nknows, mounted into the agent's container over FUSE: which\nprovider, which of its volumes, where in it, and where it appears\nin the container. Which of the two it is, is which list of the\n[`Frame`](super::Frame) it is on.\n\n# Any provider's volume, the daemon between\n\nA volume is one provider's, and a container runs on one provider;\na FUSE mount is how a container reaches a volume that is not its\nown provider's. The daemon stands between: it holds the volume\nserved on its provider — the provider protocol's `volumes::fuse_serve`,\nwhich answers the nine asks a FUSE mount makes — and answers the\ncontainer's provider, which relays the mount's asks, by forwarding\neach ask to that FUSE serve as it is and each answer back. Every mount\nnames its own provider, so one agent's mounts may come from\nseveral; the daemon opens one FUSE serve per distinct provider and\nvolume for the agent's life. The provider named may be the one\nthe agent runs on. Nothing forbids it, though a\n[`VolumeMount`](super::VolumeMount) on the create's\n[`Provider`](super::Provider) reaches the same volume without the\nround trips.\n\nEvery one is mounted before the agent runs, as a filesystem the\ndaemon serves: the mount point is the file or the directory\nitself, made if absent with every missing parent directory made\ntoo, and the directory around it stays whatever the image or\nanother mount made it. Nothing copies the contents in or reads\nthem back, and nothing is buffered anywhere along the way: every\nstat, every read of a piece, every write of a piece, every\ntruncation, every change of mode, owner or times, every listing,\nremoval, rename and new directory in the container is one ask,\nanswered from the volume in place as it comes — so what the\ncontainer sees is the volume as it is, with the mode, owner and\ntimes the volume records, and what it writes lands in it as it is\nwritten. It is for the credential files vendor CLIs rewrite when\nthey refresh a login, kept in a volume of a provider that runs\nbeside the daemon.\n\n# The volume's mode\n\nA persistent volume changes in place. An ephemeral volume is\nserved on a layer of the FUSE serve's own: the container starts from\nthe volume as it is, its changes land in the layer, the layer holds\nat most the mount's [`overlay_disk`](Self::overlay_disk) bytes, and\nthe layer goes when the agent does. A read-only volume is served read-only\nto the container: every read, listing and stat goes through, and\nevery write, truncation, change of attributes, removal, rename and\nnew directory is refused by the volume's provider, the program\nseeing a read-only filesystem.\n\n# The volume is held for the run's life\n\nAs its provider holds a volume a container mounts: from the\nmoment the agent's container starts until its run ends — the\ncontainer stopped as unused, deleted, or gone with its provider —\nthe volume is served, and its provider refuses to examine, read,\nwrite, walk, resize or delete it meanwhile; between runs it is\nfree. Any number of the caller's agents may mount one ephemeral\nor read-only volume at once, beside any container of that\nprovider that mounts it; a persistent volume has at most one FUSE\nserve at a time and none beside a running container, and the\ndaemon's serve for this agent's run is that serve. A serve the\nprovider refuses at a start — no such volume, one held to itself,\na persistent one served or mounted by anyone — is the start's\nerror, kept in the agent's log; the create checks only that the\nprovider is one the daemon knows.\n\nA FILE mount is one regular file that can be read and overwritten\nin place — opened, truncated, written, closed — but never deleted\nor moved, and never replaced by a rename: the mount point is the\nfile itself, and the kernel refuses to unlink or rename a mount\npoint, so a program that saves by writing a temporary beside the\nfile and renaming it over the file fails at the rename. A\nDIRECTORY mount is for that program: a whole tree, whose every\nentry can be created, overwritten by either method, renamed and\ndeleted, and whose root alone is fixed.\n\n# A volume on another daemon\n\nA mount may name a volume that is no provider of this daemon's:\none on a remote daemon, named by [`daemon`](Self::daemon), this\ndaemon's record of it, and reached beyond it along\n[`route`](Self::route). The provider and the volume are then that\ndaemon's, named as that daemon names them. The rules:\n\n1. **One permission here.** Naming a remote daemon's volume takes\n   the daemons grant's `relay` over the record `daemon` names — the\n   one permission to use a remote daemon — and nothing else of this\n   daemon's: it knows nothing of that daemon's providers or\n   volumes, and judges none of them.\n2. **The rest is the other daemon's.** At the run's start the\n   daemon opens that daemon's\n   [`volumes::fuse_serve`](crate::daemon::endpoints::volumes::fuse_serve)\n   of the volume, as the account its record names, with `route` as\n   the request's [`relay`](crate::shared::relay::Relay), and answers\n   the container's asks from it. Whether that account may be\n   served the volume — its `fuse_serve` grant there — and every\n   `relay` along the route are each daemon's own to judge, as a\n   relayed request of any kind is judged. A serve refused is the\n   start's error.\n3. **Fixed at the create.** The record and the route are part of\n   the mount, and a mount is never changed, only added.\n4. **The record is in use.** A remote daemon's record a mount names\n   is not deleted while the agent or the tool that names it exists.\n\n# A serve that ends ends the run\n\nA mount is a promise that the container can read and write what it\nmounted. Where the mount's serve ends before the run does — the\nvolume's provider gone, or the connection to the volume's daemon\ngone, at any hop — the run is ended as failed, its reason\n`mount_lost`, for a volume of this daemon's and of another's alike.\n\nNothing here says a mount may not change: the daemon forwards\nevery mutation, the volume's provider allows what its volume\nallows, and the program in the container sees that provider's own\nrefusals.",
        "type": "object",
        "properties": {
          "daemon": {
            "description": "The remote daemon the volume is on, by the ID of this daemon's\nrecord of it — and so the account of ours it is reached as.\nAbsent, the volume is a provider's of this daemon's own. An ID\nno record has is the create's error; the caller must hold the\ndaemons grant's `relay` over the record.",
            "anyOf": [
              {
                "$ref": "#/$defs/DaemonId"
              },
              {
                "type": "null"
              }
            ]
          },
          "route": {
            "description": "The remote-daemon records the serve is relayed through beyond\n[`daemon`](Self::daemon), each by its ID on the daemon before\nit: the volume is on the last. Empty — the default — the volume\nis on `daemon`. Stated only with `daemon`: a route with no\ndaemon is the create's error.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/DaemonId"
            }
          },
          "provider": {
            "description": "Which provider holds the volume: the same object the create's\n[`Provider`](super::Provider) names one by, and an agent's log\nnames one by — its `(issuer, subject)`. A provider the daemon\ndoes not accept by that identity is the create's error.\nFor a volume on another daemon, a provider of THAT daemon's,\nwhich this daemon does not check.",
            "$ref": "#/$defs/Peer"
          },
          "volume_name": {
            "description": "Which of that provider's volumes, by the name its listing gives\nit, as the daemon lists that provider's volumes. A name the\nprovider holds no volume by is the create's error. Naming it\ntakes the `mount` grant over it: see\n[`grant`](crate::daemon::grant). For a volume on another\ndaemon, neither is checked here: `relay` over the daemon's\nrecord is the grant, and the volume is that daemon's to find.",
            "type": "string"
          },
          "volume_relative_path": {
            "description": "Where in that volume, as path components from the volume's\nroot; empty is the volume itself. A file mount names a regular\nfile, a directory mount a directory, and either must exist\nwhen the agent is created; a path at which nothing is, or at\nwhich what is there is not of the kind its list says, is the\ncreate's error. No component is empty, `.` or `..`.",
            "type": "array",
            "items": {
              "type": "string"
            }
          },
          "volume_mode": {
            "description": "The mode the volume is meant to be in: `persistent`, it keeps\nwhat is written into it; `ephemeral`, every change is discarded\nafterwards, with the container or with the FUSE serve; `read_only`,\nnothing changes it. The mode is the volume's own, on its\nprovider — its listing reports it,\n[`volumes::create`](crate::provider::endpoints::volumes::create)\nstates it and\n[`volumes::edit`](crate::provider::endpoints::volumes::edit)\nchanges it; see [`Mode`] — and this states which mode this\nmount means the volume to have. The daemon sends it to the\nprovider with the mount, and a volume in another mode refuses\nthe run — or, for a mount served across providers, its FUSE serve —\nwhich is the agent's or tool's start error; nothing changes a\nvolume's mode but a `volumes edit`.",
            "$ref": "#/$defs/Mode"
          },
          "overlay_disk": {
            "description": "The most bytes the FUSE serve's own layer may hold, for an\nephemeral volume: present exactly when\n[`volume_mode`](Self::volume_mode) is `ephemeral`, absent\notherwise, and a mount that has it or lacks it the other way\nround is the create's error. The daemon carries it into the\n`overlay_disk` of the\n[`volumes::fuse_serve`](crate::provider::endpoints::volumes::fuse_serve)\nit opens for the mount, so it is that request's rule: the\nprovider sets the bytes aside for the agent's life and refuses\nthe FUSE serve when it cannot, and a change inside the container\nthat would take the layer past them fails.",
            "type": [
              "integer",
              "null"
            ],
            "format": "uint64",
            "minimum": 0
          },
          "container_path": {
            "description": "Where the mount appears inside the container, as path\ncomponents from the container's root, as\n[`container_path`](super::VolumeMount::container_path) is for\na volume on the create's provider.\n\nNo component is empty, `.` or `..`. The path is not the root,\nis no other mount's, and lies inside no other mount's — a\nvolume's or a FUSE one's — and no other mount's lies inside\nit.",
            "type": "array",
            "items": {
              "type": "string"
            }
          }
        },
        "required": [
          "provider",
          "volume_name",
          "volume_relative_path",
          "volume_mode",
          "container_path"
        ]
      },
      "DaemonId": {
        "description": "A remote daemon's record, by the hash of what it reaches and as whom: base62, the shortest form.",
        "type": "string",
        "pattern": "^[0-9A-Za-z]{1,11}$"
      },
      "Mount": {
        "description": "A path of the agent container, mounted at a path of the tool\ncontainer over FUSE: source before destination, the order a mount\nreads in everywhere else. Which of the two it is — a file or a\ndirectory — is which of the [`Template`](super::Template)'s two\nagent lists it is on, `agent_fuse_file_mounts` or\n`agent_fuse_directory_mounts`. A mount of a provider's volume is\nanother thing, and is on the lists without `agent_`.\n\nThe caller serves the agent container's path live — a\n`containers::fuse_serve` of it, or of the directory holding a file —\nand makes the mount in the tool container as a FUSE mount answered\nfrom that FUSE serve, so every read, write, listing, removal, rename and\nnew directory the tool makes is one ask answered from the agent's\nown filesystem, where the agent sees it at once. Nothing is copied:\nthe two containers share the path for as long as both run.",
        "type": "object",
        "properties": {
          "agent_path": {
            "description": "Where it is in the agent container, as path components from the\nagent container's root — the shape every path in this crate\ntakes. No component is empty, `.` or `..`, and the path is not\nthe root: a file on the file list, a directory on the directory\nlist.",
            "type": "array",
            "items": {
              "type": "string"
            }
          },
          "tool_path": {
            "description": "Where it appears in the tool container, as path components from\nthe tool container's root, under the rules a\n[`Container`](crate::shared::containers::request::Container)\nstates for its mounts: not the root, no other mount's, inside\nno other mount's, and no other mount's inside it.",
            "type": "array",
            "items": {
              "type": "string"
            }
          }
        },
        "required": [
          "agent_path",
          "tool_path"
        ]
      },
      "Expose": {
        "description": "One door of a tool, to be reached at a public URL: see\n[`expose`](super).\n\n```json\n{\"door\":\"frontend\"}\n{\"door\":\"api\",\"provider\":{\"issuer\":\"…\",\"subject\":\"…\"},\"path\":\"bot\"}\n```",
        "type": "object",
        "properties": {
          "door": {
            "description": "Which door. The image's document must state it: a door the\nimage does not declare is exposed, and every request to it is\ndeclined.",
            "$ref": "#/$defs/ExposeDoor"
          },
          "provider": {
            "description": "The provider that serves the URL, by its [`Identity`], as the\ndaemon knows it. Absent, the daemon chooses, by rule 2 of\n[`expose`](super). A provider the daemon has no record of is\nthe error of whatever names the entry.",
            "anyOf": [
              {
                "$ref": "#/$defs/Peer"
              },
              {
                "type": "null"
              }
            ]
          },
          "path": {
            "description": "The last part of the URL: one\n[`path::valid`](crate::provider::endpoints::expose::path::valid)\nstates, and any other is the error of whatever names the\nentry. Absent, the daemon derives it, by rule 3 of\n[`expose`](super).",
            "type": [
              "string",
              "null"
            ]
          }
        },
        "additionalProperties": false,
        "required": [
          "door"
        ]
      },
      "ExposeDoor": {
        "description": "One of a tool program's two doors. Snake case on the wire:\n`\"frontend\"`, `\"api\"`.",
        "oneOf": [
          {
            "description": "Its [frontend](crate::shared::containers::frontend), beneath\n`/frontend`.",
            "type": "string",
            "const": "frontend"
          },
          {
            "description": "Its [API](crate::shared::containers::api), beneath `/api`.",
            "type": "string",
            "const": "api"
          }
        ]
      }
    }
  },
  "memory": 268435456,
  "disk": 268435456,
  "chat": {
    "prompt_modalities": {
      "image": false,
      "audio": false,
      "file": false
    }
  },
  "structured_decisions": {
    "prompt_modalities": {
      "image": false,
      "audio": false,
      "file": false
    },
    "instruction_modalities": {
      "image": false,
      "audio": false,
      "file": false
    },
    "choice_modalities": {
      "image": false,
      "audio": false,
      "file": false
    }
  },
  "mode": "lazy"
}
---
# Scaffold agent

An agent with no model, which answers with fixed words. It is a
starting point: every thing a Diverge agent can do is in it, each done
once.

## Arguments

```json
{ "greeting": "Hello", "dependencies": [] }
```

- **`greeting`:** what the agent's greeting begins with. Absent,
  `Hello`.
- **`dependencies`:** the tools the agent depends on, each a tool
  image with what a tool of it gets and is made with:
  `{"image":{…},"extra_memory":0,"extra_disk":0,"arguments":{…}}`. The
  daemon deploys them for the agent and serves them to it. Absent,
  none.

It takes no credential.

## Chat

It takes text, and no image, audio or file. By a message's first word:

| the message | what the agent does |
|---|---|
| `call <tool> {…}` | calls that tool, by the name the agent is served it under, with those arguments |
| `later` | asks for a run of its own, which begins when this one has ended |
| `daemon` | says the daemon's version |
| anything else | greets, says how many messages it and its image have answered, and names the tools it is served |

## Structured decisions

It answers every question evenly, whatever is asked: one half for a
yes or no, and the same probability for every option and every level.

## What it keeps

How many messages it has answered, in its own database, and how many
every agent of the image has answered, in the image's. It keeps no
conversation.

## What it needs

256 MiB of memory and 256 MiB of disk. It asks the daemon for no
permission.
