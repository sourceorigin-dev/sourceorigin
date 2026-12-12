# Project pages and releases

**Proposed.** Give a project a useful homepage as soon as it has one
repository. Let maintainers publish a guide and a tested set of releases
when the project grows. The [project catalog](platform.md#the-first-catalog)
can ship before any of this.

## What goes under version control

Start with the README from the default repository's default target.
Suggest the first repository as the default. A project with no readable
README still has its description and links to the repositories the reader
can access.

For a custom page, the project owner selects a repository, target and file
in project settings. Use a stable repository ID. The source can be a
directory in the product repository today and move to a documentation
repository later. Changing the default clone destination leaves this
selection alone.

```toml
# Example project.toml in the source chosen by the owner
overview = "welcome.md"

[[guides]]
title = "Host your first repository"
path = "guides/hosting.md"

[[guides]]
title = "Connect a client"
path = "guides/clients.md"
```

Resolve relative paths and images at the same acceptance as the file.
Preview the complete page on a proposed change. Landing it publishes the
update. A maintainer can revert the change through the usual review flow.
Start with Markdown and links. SourceOrigin renders release, activity and
repository information from the public APIs.

Selecting a source delegates editing the page to people who can land on
that target. Show the owner who can publish before they confirm. A team
can pick a dedicated target with stricter review rules. Finding a file
called `project.toml` in a repository grants no rights over the project.

Keep the name claim, owner, repository list, publication source and
integration credentials in SourceOrigin. Each repository keeps its own
[`meta` and `policy` targets](origin.md#portable-metadata). A fork can
reuse the guide without inheriting the original project's identity.

## What visitors see

At `/sourceorigin`, lead with what someone can do with the project and
how to start. Put the latest stable release and its documentation beside
the introduction. Give each visible repository a short explanation of
when to open it. At `/sourceorigin/origin`, go straight to the code.

Give contributors a **Work** view at `/sourceorigin/-/work`. Reuse the
[inbox](platform.md#notifications) filtered to this project. A reviewer
can resume a change where they left off, even if it spans a stack. Keep
the public overview available at the same address for everyone.

Public content must be readable anonymously, including every embedded
asset. Check current access even for cached pages and old releases.
Hide inaccessible repositories, activity and counts. If the source goes
private, fall back to the catalog overview. Offer maintainers a preview
as a signed-out visitor.

## Coordinating releases

Show [individual releases](origin.md#releases-and-channels) first.
A project can have several deliverables in one repository, or several
repositories that ship independently. A version for the whole project
only helps when someone wants to use a specific combination.

For example, a compatibility release could pair an Origin CLI build with
a particular version of the hosting software. A second release could
update the host while keeping the CLI unchanged.

1. Select the existing releases to include. For each component record a
   name, its own version, the repository's genesis ID, the exact release
   acceptance and any artifact digests. Two packages built from one
   acceptance can have different names, versions and digests.
2. Generate a small manifest and release notes in a designated repository.
   Include the exact documentation source acceptance. Review the diff
   from the previous release and run compatibility checks against these
   inputs. A newer component release never silently changes the candidate.
3. Publish by landing the reviewed manifest on a protected project release
   target in that repository. Its signed acceptance identifies the set.
   Use Origin statements for checks and registry results. Publication
   needs one landing, with no coordinated writes to the other repositories.
4. Index that acceptance in SourceOrigin. Announcements and deployments
   follow independently. A failed delivery can retry against the same
   acceptance. A correction gets a new release.

Keep the manifest and notes in the accepted tree so a rebuild can recover
them even if a statement's log payload expires. A public manifest must
only contain information intended for publication. Private build details
belong in a separate restricted record.

At `/sourceorigin/-/releases/<version>`, show the corresponding guide,
downloads and changes since the previous release. Let T3 Code open the
exact component sources for investigation. Keep deployments in piqueld
and show which release actually reached each environment to authorized
users.

**Open.** Which projects need coordinated releases, how to handle
withdrawn components and how to preserve old release links when the
publishing repository moves out of the project.
