"""Fixed benchmark inputs shared by every implementation.

Do not edit these inputs after results have been published. Changing them
makes old and new numbers incomparable.
"""

# Real-world templates: GitHub REST hypermedia URLs (from https://api.github.com/),
# Google API discovery-style paths, and RFC 6570 section 1.2/3.2 examples.
CORPUS = [
    # GitHub REST API (root hypermedia + common resources)
    "https://api.github.com/user/repos{?type,page,per_page,sort}",
    "https://api.github.com/repos/{owner}/{repo}",
    "https://api.github.com/repos/{owner}/{repo}/issues{/number}",
    "https://api.github.com/repos/{owner}/{repo}/issues{?milestone,state,assignee,creator,mentioned,labels,sort,direction,since,per_page,page}",
    "https://api.github.com/repos/{owner}/{repo}/pulls{/number}",
    "https://api.github.com/repos/{owner}/{repo}/contents/{+path}{?ref}",
    "https://api.github.com/repos/{owner}/{repo}/git/blobs{/sha}",
    "https://api.github.com/repos/{owner}/{repo}/compare/{base}...{head}",
    "https://api.github.com/repos/{owner}/{repo}/releases{/id}",
    "https://api.github.com/repos/{owner}/{repo}/assignees{/user}",
    "https://api.github.com/repos/{owner}/{repo}/branches{/branch}",
    "https://api.github.com/repos/{owner}/{repo}/{archive_format}{/ref}",
    "https://api.github.com/search/code?q={query}{&page,per_page,sort,order}",
    "https://api.github.com/search/issues?q={query}{&page,per_page,sort,order}",
    "https://api.github.com/search/repositories?q={query}{&page,per_page,sort,order}",
    "https://api.github.com/search/users?q={query}{&page,per_page,sort,order}",
    "https://api.github.com/users/{user}",
    "https://api.github.com/users/{user}/orgs",
    "https://api.github.com/users/{user}/repos{?type,page,per_page,sort}",
    "https://api.github.com/orgs/{org}",
    "https://api.github.com/orgs/{org}/repos{?type,page,per_page,sort}",
    "https://api.github.com/gists{/gist_id}",
    "https://api.github.com/notifications{?all,participating,since,before,page,per_page}",
    "https://api.github.com/user/starred{/owner}{/repo}",
    "https://uploads.github.com/repos/{owner}/{repo}/releases/{id}/assets{?name,label}",
    # Google API discovery-style
    "https://www.googleapis.com/drive/v3/files/{fileId}{?fields,supportsAllDrives}",
    "https://www.googleapis.com/storage/v1/b/{bucket}/o/{object}{?alt,generation}",
    "https://sheets.googleapis.com/v4/spreadsheets/{spreadsheetId}/values/{range}{?majorDimension,valueRenderOption}",
    "https://compute.googleapis.com/compute/v1/projects/{project}/zones/{zone}/instances{?filter,maxResults,pageToken}",
    "https://pubsub.googleapis.com/v1/{+topic}:publish",
    "https://bigquery.googleapis.com/bigquery/v2/projects/{+projectId}/datasets/{+datasetId}/tables{?maxResults,pageToken}",
    "https://gmail.googleapis.com/gmail/v1/users/{userId}/messages/{id}{?format,metadataHeaders*}",
    "https://www.googleapis.com/calendar/v3/calendars/{calendarId}/events{?timeMin,timeMax,singleEvents,orderBy}",
    "https://www.googleapis.com/youtube/v3/search{?part,q,maxResults,type}",
    # RFC 6570 examples covering every operator, prefix and explode
    "{var}",
    "{+path}/here",
    "{#path:6}/here",
    "X{.list*}",
    "{/var:1,var}",
    "{;keys*}",
    "{?x,y,empty}",
    "?fixed=yes{&x}",
    "map?{x,y}",
    "{+half}",
    "{base}index",
    "{/list*,path:4}",
    "{;hello:5}",
    "{?var:3}",
    "{&keys*}",
    "{.dom*}",
]

# Variables covering every name used in CORPUS.
CORPUS_VARS = {
    "type": "owner", "page": 2, "per_page": 100, "sort": "updated",
    "owner": "python-hyper", "repo": "uritemplate", "number": 1234,
    "milestone": "*", "state": "open", "assignee": "none", "creator": "octocat",
    "mentioned": "hubot", "labels": ["bug", "ui", "@high"], "direction": "desc",
    "since": "2026-01-01T00:00:00Z", "path": "/foo/bar", "ref": "main",
    "sha": "aa218f56b14c9653891f9e74264a383fa43fefbd", "base": "main",
    "head": "feature/x y", "id": 42, "user": "octocat", "branch": "release/1.0",
    "archive_format": "tarball", "query": "addClass in:file language:js repo:jquery/jquery",
    "order": "asc", "org": "python-hyper", "gist_id": "aa5a315d61ae9438b18d",
    "all": True, "participating": False, "before": "2026-12-01T00:00:00Z",
    "name": "foo bar.zip", "label": "Release Asset (macOS)",
    "fileId": "1A2b3C4d5E", "fields": "id,name,mimeType", "supportsAllDrives": True,
    "bucket": "my-bucket", "object": "dir/file name.txt", "alt": "media", "generation": 7,
    "spreadsheetId": "1BxiMVs0XRA5nFMdKvBdBZjgmUUqptlbs74OgvE2upms", "range": "Sheet1!A1:D5",
    "majorDimension": "ROWS", "valueRenderOption": "FORMATTED_VALUE",
    "project": "my-project", "zone": "us-central1-a", "filter": 'status = "RUNNING"',
    "maxResults": 500, "pageToken": "CgwI_abc", "topic": "projects/p/topics/t",
    "projectId": "p", "datasetId": "d", "userId": "me", "format": "metadata",
    "metadataHeaders": ["From", "Subject"], "calendarId": "primary",
    "timeMin": "2026-12-01T00:00:00Z", "timeMax": "2026-12-31T00:00:00Z",
    "singleEvents": True, "orderBy": "startTime", "part": "snippet",
    "q": "rust python", "var": "value", "half": "50%", "x": "1024", "y": "768",
    "empty": "", "hello": "Hello World!", "list": ["red", "green", "blue"],
    "keys": {"semi": ";", "dot": ".", "comma": ","}, "dom": ["example", "com"],
}

# Level 1: plain {var} substitution.
LEVEL1_TEMPLATE = "https://api.github.com/repos/{owner}/{repo}/issues/{number}"
LEVEL1_VARS = {"owner": "python-hyper", "repo": "uritemplate", "number": "1234"}

# Level 4: every operator, prefix modifiers and explode, with list and dict values.
LEVEL4_TEMPLATE = (
    "{scheme}://{host}{/segments*}{/name:5}{.ext}{;params*}{?q,list}{&keys*}{#frag}{+rest}"
)
LEVEL4_VARS = {
    "scheme": "https",
    "host": "example.com",
    "segments": ["a b", "c/d", "ünï"],
    "name": "longfilename",
    "ext": "tar.gz",
    "params": {"x": "1", "y": "two words"},
    "q": "search term?",
    "list": ["red", "green", "blue"],
    "keys": {"semi": ";", "dot": ".", "comma": ","},
    "frag": "section 2",
    "rest": "/foo/bar?baz=1",
}

# Realistic one-shot call, as done by PyGithub / google-api-python-client.
ONESHOT_TEMPLATE = "https://api.github.com/repos/{owner}/{repo}/issues{?state,labels,sort,per_page,page}"
ONESHOT_VARS = {
    "owner": "python-hyper",
    "repo": "uritemplate",
    "state": "open",
    "labels": ["bug", "help wanted"],
    "sort": "updated",
    "per_page": 100,
    "page": 3,
}

# Partial expansion: some variables missing.
PARTIAL_TEMPLATE = "https://api.github.com/repos/{owner}/{repo}/contents/{+path}{?ref}"
PARTIAL_VARS = {"owner": "python-hyper", "repo": "uritemplate"}

BULK_N = 100_000
BULK_TEMPLATE = "https://api.github.com/repos/{owner}/{repo}/issues/{number}/comments{?page,per_page}"
