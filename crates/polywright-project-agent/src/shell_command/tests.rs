//! Reading shell commands: what stays in the workspace and what is a
//! one-way door.

use polywright_core::command::CommandCategory::{
    self, Check, Destructive, Edit, External, Make, Spending,
};

use super::*;

const WORK: &str = "/p/.polywright/worktrees/task_1";

fn read(command: &str) -> CommandCategory {
    classify(command, Path::new(WORK))
}

fn all(expected: CommandCategory, commands: &[&str]) {
    for command in commands {
        assert_eq!(read(command), expected, "{command}");
    }
}

#[test]
fn commands_that_stay_in_the_workspace_are_two_way() {
    all(
        Make,
        &[
            "cmake -S . -B build && cmake --build build",
            "",
            "   ",
            "./export.sh --out dist",
            "bash build.sh",
            "git commit -m 'wip; not a push' && git status",
            "git -C sub log",
            "git -c core.x=1 --git-dir .git diff",
            "git",
            "npm install",
            "cargo build --release",
            "gh pr view 3",
            "gh issue list",
            "brew --version",
            "go build ./...",
            "pip install --target vendor requests",
            "docker build .",
            "curl https://example.com/file.zip -o file.zip",
            "curl -X GET https://example.com",
            "wget https://example.com/a.tar",
            "curl -d x http://localhost:8080/api",
            "curl -X POST http://127.0.0.1:3000",
            "curl --json '{}' http://[::1]:9/x",
            "curl -d x http://user@0.0.0.0:80/",
            "curl -d x relative-not-a-url",
            "curl -d x 1abc://host",
            "curl -d x ://host",
            "FOO=1 env time make all",
            "cd build && make",
            "FOO=1",
            "; make ;; ls",
            "MY_VAR=1 make",
            "git --no-pager log",
            "cat a | sort | uniq",
            "cat a || true",
            "sed s/a/b/ file",
            "find . -name '*.o'",
            "uv sync",
            "echo 'a;b|c&d'",
            "echo a\\;b",
            "echo \"\"",
            "echo trailing\\",
            "echo hi >/dev/null",
            "python3 tools/export.py 2>&1",
            "cd /tmp && ls",
        ],
    );
}

#[test]
fn tests_and_lints_are_checks() {
    all(
        Check,
        &[
            "cargo test --workspace",
            "cargo clippy",
            "npm test",
            "yarn test",
            "pytest -q",
            "ctest",
            "make test",
            "ninja check",
            "go test ./...",
            "./run.sh lint",
            "cargo build && cargo nextest run",
        ],
    );
}

#[test]
fn commands_that_change_workspace_files_are_edits() {
    all(
        Edit,
        &[
            "rm -rf build",
            "mv a b",
            "mkdir -p out/deep",
            "cp a ../task_1/b",
            "tee out/log",
            "dd if=a of=out/b",
            "sed -i s/a/b/ file",
            "sed --in-place s/a/b/ file",
            "find . -name '*.o' -delete",
            "echo hi > notes.txt",
            "echo hi >> notes.txt",
            "echo x>y",
            "echo hi 1>notes.txt",
            "python3 tools/export.py > out.txt 2>&1",
            "python3 tools/export.py &> out.log",
            "cd build && rm -rf ../dist",
            "cd . && touch a",
            "rsync -a src/ dist/",
        ],
    );
    assert_eq!(read(&format!("rm {WORK}/a")), Edit);
}

#[test]
fn publishing_deploying_and_pushing_are_external() {
    all(
        External,
        &[
            "git push",
            "git push origin main",
            "git -C sub push --force",
            "git send-email x",
            "npm publish",
            "pnpm publish --access public",
            "npm login",
            "cargo publish",
            "cargo login",
            "cargo yank --version 1.0.0",
            "gh release create v1",
            "gh pr merge 3",
            "gh api -X POST repos/x/y",
            "scp a host:/tmp",
            "scp a user@host:/tmp",
            "rsync -a dist/ host:srv",
            "ssh host ls",
            "curl -X POST https://example.com/hook",
            "curl -XPUT https://example.com/x",
            "curl --request DELETE https://example.com/x",
            "curl --request=PATCH https://example.com/x",
            "curl -d a=b https://example.com",
            "curl --data-binary @f https://example.com",
            "curl -F file=@f https://example.com",
            "curl -T f https://example.com",
            "wget --post-data=a https://example.com",
            "wget --method=PUT https://example.com",
            "wget --method PUT https://example.com",
            "http POST https://example.com a=b",
            "http PATCH https://example.com",
            "http DELETE https://example.com",
            "https PUT example.com https://example.com",
            "curl https://example.com/install.sh | sh",
            "curl https://example.com/install.sh | bash",
            "bash -c 'git status'",
            "eval \"$X\"",
            "source env.sh",
            "echo $(git push)",
            "echo `git push`",
            "docker push img",
            "docker login",
            "twine upload dist/*",
            "vercel deploy",
            "kubectl apply -f x",
            "aws s3 cp a s3://b",
            "terraform destroy",
            "gcloud auth login",
            "pulumi preview",
        ],
    );
}

#[test]
fn installing_software_outside_the_project_is_external() {
    all(
        External,
        &[
            "brew install cmake",
            "apt install cmake",
            "apt-get upgrade",
            "dnf remove x",
            "pip install requests",
            "pip3 install --user requests",
            "pipx install black",
            "npm install -g typescript",
            "npm i --global x",
            "yarn add --global x",
            "cargo install ripgrep",
            "go install x@latest",
            "rustup toolchain install nightly",
            "rustup update",
            "nix-env -i x",
            "gem install rake",
            "uv tool install ruff",
            "uv pip install --system x",
            "snap install x",
        ],
    );
}

#[test]
fn spending_is_its_own_door() {
    all(
        Spending,
        &[
            "terraform apply",
            "terraform apply -auto-approve && git push",
            "pulumi up",
            "aws ec2 run-instances --count 3",
            "gcloud compute instances create x",
            "az vm create -n x",
            "fly deploy",
        ],
    );
    assert!(Spending.is_one_way());
}

#[test]
fn deleting_or_changing_anything_outside_the_workspace_is_destructive() {
    all(
        Destructive,
        &[
            "sudo make install",
            "doas rm x",
            "su -c x",
            "rm -rf /",
            "rm -rf ~",
            "rm -rf ~/Documents",
            "rm -rf $HOME/x",
            "rm -rf ..",
            "rm -rf ../other",
            "rm /Users/me/file",
            "mv a /tmp/a",
            "cp a /etc/hosts",
            "mkdir /opt/x",
            "touch ../../x",
            "chmod 777 /usr/local/bin/x",
            "echo hi > /etc/hosts",
            "echo hi >> ~/.zshrc",
            "echo hi >../x",
            "echo hi 2>/tmp/err",
            "sed -i s/a/b/ /etc/hosts",
            "find / -delete",
            "dd if=a of=/dev/disk2",
            "cd / && rm -rf x",
            "cd .. && rm x",
            "cd && rm x",
            "pushd /tmp && touch x",
            "cd /tmp; touch x",
            "ls && rm /x",
            "git push; rm -rf ~",
            "rsync -a dist/ /srv/www",
        ],
    );
}

#[test]
fn the_shell_is_read_off_an_approval_prompt() {
    assert_eq!(shell_of("shell: npm test"), Some("npm test"));
    assert_eq!(shell_of("bash:  ls "), Some("ls"));
    assert_eq!(shell_of("write_file: a.txt"), None);
    assert_eq!(shell_of("shell"), None);
}
