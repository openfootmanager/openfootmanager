//! A package checked on the packages it is stacked on (#1364): what `ofm-cli validate --base` runs,
//! using the game's stack merge.

use std::path::{Path, PathBuf};

use super::package::{
    PackageError, WorldPackage, competition_findings, load_world_package, load_world_package_files,
    load_world_package_from_ofm, merge_world_packages, validate_package,
};
use super::package_warnings::{package_warnings, stack_checked_warnings};

/// A package as `validate` reads it: a directory by its own load, an archive by the runtime read
/// (permissive, so an installed package keeps working) and then the full set of checks, asked for
/// explicitly because validating is the point.
fn read_for_validation(path: &Path) -> (WorldPackage, Vec<PackageError>) {
    if path.is_dir() {
        return load_world_package(path);
    }
    let (package, mut errors) = load_world_package_from_ofm(path);
    errors.extend(validate_package(&package));
    (package, errors)
}

/// A package as the stack reads it: files and ids only, its references left to the merge, whether
/// it is a directory or an archive (the game reads an installed package the same way).
fn read_for_the_stack(path: &Path) -> (WorldPackage, Vec<PackageError>) {
    if path.is_dir() {
        load_world_package_files(path)
    } else {
        load_world_package_from_ofm(path)
    }
}

/// What a check on bases found.
pub struct StackCheck {
    /// The package as read, with its own problems.
    pub package: WorldPackage,
    /// Its problems, or what the merge reported.
    pub errors: Vec<PackageError>,
    /// Authoring warnings for this package, including risks introduced on its bases.
    pub warnings: Vec<PackageError>,
    /// Whether the stack merge actually ran. False when there were no bases, or when the package or
    /// a base could not be read first: its club references were then not checked, whatever else
    /// is reported.
    pub merged: bool,
}

impl StackCheck {
    fn unmerged(package: WorldPackage, errors: Vec<PackageError>) -> Self {
        Self {
            warnings: package_warnings(&package),
            package,
            errors,
            merged: false,
        }
    }
}

/// A package (a directory or a `.ofm`) checked on the packages it is stacked on: `bases` (a
/// directory or an archive each), then the package, merged as the game merges a stack it starts a
/// career on.
///
/// With no base it stops at the package's own problems, since alone a patch's club references are
/// the stack's to decide (#1271). With bases it adds what the merge reports unless the package already has
/// problems of its own, so none is reported twice. A base that cannot be read, or the package when
/// read again for the merge, reports its read problems instead, and `merged` says the merge did
/// not run.
pub fn stack_check(path: &Path, bases: &[PathBuf]) -> StackCheck {
    let (package, errors) = read_for_validation(path);
    let is_patch = package
        .meta
        .as_ref()
        .is_some_and(|meta| meta.package_type == "patch");
    // Only defer missing targets to a merge that will check them again.
    // If another error prevents the merge, retain the complete diagnostic.
    let blocking = errors
        .iter()
        .any(|error| !is_patch || error.code != super::competition_def::UNKNOWN_BERTH_TARGET);
    if blocking || bases.is_empty() {
        return StackCheck::unmerged(package, errors);
    }
    let mut stack = Vec::with_capacity(bases.len() + 1);
    for base in bases {
        let (loaded, base_errors) = read_for_the_stack(base);
        if !base_errors.is_empty() {
            return StackCheck::unmerged(package, base_errors);
        }
        stack.push(loaded);
    }
    // The merge consumes what it is given and a package is not `Clone`, so the package is read a
    // second time, as the stack reads it.
    let (for_the_stack, stack_errors) = read_for_the_stack(path);
    if !stack_errors.is_empty() {
        return StackCheck::unmerged(package, stack_errors);
    }
    // A patch always applies last. Resolve multiple bases together so that a
    // warning spanning two bases is attributed to them, not the final patch.
    if is_patch && stack.len() > 1 {
        let (base, _) = merge_world_packages(stack);
        stack = vec![base];
    }
    let prior = stack
        .first()
        .map(|base| competition_findings(base).1)
        .unwrap_or_default();
    stack.push(for_the_stack);
    let (merged, findings) = merge_world_packages(stack);
    StackCheck {
        warnings: stack_checked_warnings(&package, &merged, &prior),
        package,
        errors: findings,
        merged: true,
    }
}

/// [`stack_check`] without the account of whether the merge ran.
pub fn check_world_package_on_bases(
    path: &Path,
    bases: &[PathBuf],
) -> (WorldPackage, Vec<PackageError>) {
    let check = stack_check(path, bases);
    (check.package, check.errors)
}
